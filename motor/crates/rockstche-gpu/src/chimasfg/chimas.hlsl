// Chimas Gen no motor: as partes entre as convoluções (que rodam no DirectML).
// Cada imagem é um buffer de canais separados (C x H x W): A, C, P e o resultado
// em float; o que entra e sai do DirectML em FP16, dois valores por uint.

cbuffer K : register(b0)
{
    uint W, H;        // tamanho de trabalho (imagens A, C, P)
    uint w, h;        // tamanho da entrada da escala (W/s, H/s)
    uint s;           // escala (8, 4, 2, 1)
    uint primeiro;    // 1 na primeira escala
    uint anterior;    // 1 se a rede usa o quadro anterior P
    uint ow, oh;      // tamanho da saída do bloco
    uint refina;      // 1 se há acabamento
    uint tempo;       // 1 se a rede recebe o instante (3x)
    float tv;         // o canal do instante: (t - 0,5) * 2 (0 no meio)
};

RWByteAddressBuffer A : register(u0);
RWByteAddressBuffer C : register(u1);
RWByteAddressBuffer P : register(u2);
RWByteAddressBuffer FL : register(u3);   // movimento: 4 x H x W (meio->A xy, meio->C xy)
RWByteAddressBuffer MK : register(u4);   // máscara: H x W
RWByteAddressBuffer XH : register(u5);   // FP16 escrito aqui (entrada do DirectML)
RWByteAddressBuffer OH : register(u6);   // FP16 lido aqui (saída do DirectML)
RWByteAddressBuffer BF : register(u7);   // float: base (3 x H x W) e resultado

float ld(RWByteAddressBuffer b, uint i) { return asfloat(b.Load(i * 4)); }
void st(RWByteAddressBuffer b, uint i, float v) { b.Store(i * 4, asuint(v)); }
float ldh(RWByteAddressBuffer b, uint i)
{
    uint v = b.Load((i >> 1) * 4);
    return f16tof32((i & 1) ? (v >> 16) : (v & 0xffff));
}

// Leitura bilinear como o warp do treino: ponto preso à imagem, vizinho preso à borda.
float3 amostra(RWByteAddressBuffer img, float x, float y)
{
    x = clamp(x, 0.0, W - 1.0);
    y = clamp(y, 0.0, H - 1.0);
    float x0 = floor(x), y0 = floor(y);
    float wx = x - x0, wy = y - y0;
    uint ix0 = (uint)x0, iy0 = (uint)y0;
    uint ix1 = min(ix0 + 1, W - 1), iy1 = min(iy0 + 1, H - 1);
    float3 r;
    [unroll] for (uint c = 0; c < 3; c++)
    {
        uint pl = c * W * H;
        r[c] = ld(img, pl + iy0 * W + ix0) * (1 - wx) * (1 - wy) + ld(img, pl + iy0 * W + ix1) * wx * (1 - wy)
             + ld(img, pl + iy1 * W + ix0) * (1 - wx) * wy + ld(img, pl + iy1 * W + ix1) * wx * wy;
    }
    return r;
}

float3 px(RWByteAddressBuffer img, uint x, uint y)
{
    uint i = y * W + x;
    return float3(ld(img, i), ld(img, W * H + i), ld(img, 2 * W * H + i));
}

// Os canais que a escala vê num pixel inteiro (X, Y) do tamanho de trabalho.
// Primeira escala: a, c, [p]. Demais: a, c, wa, wc, mov/8, máscara, [p].
void canais(uint X, uint Y, out float v[21])
{
    uint i = Y * W + X;
    float3 a = px(A, X, Y), c = px(C, X, Y);
    v[0] = a.x; v[1] = a.y; v[2] = a.z; v[3] = c.x; v[4] = c.y; v[5] = c.z;
    uint n = 6;
    [unroll] for (uint z = 6; z < 21; z++) v[z] = 0;
    if (!primeiro)
    {
        float f0 = ld(FL, i), f1 = ld(FL, W * H + i), f2 = ld(FL, 2 * W * H + i), f3 = ld(FL, 3 * W * H + i);
        float3 wa = amostra(A, X + f0, Y + f1), wc = amostra(C, X + f2, Y + f3);
        v[6] = wa.x; v[7] = wa.y; v[8] = wa.z; v[9] = wc.x; v[10] = wc.y; v[11] = wc.z;
        v[12] = f0 / 8; v[13] = f1 / 8; v[14] = f2 / 8; v[15] = f3 / 8;
        v[16] = ld(MK, i);
        n = 17;
    }
    if (anterior)
    {
        float3 p = px(P, X, Y);
        // n é 6 ou 17: escrever nos dois lugares possíveis sem índice dinâmico
        if (n == 6) { v[6] = p.x; v[7] = p.y; v[8] = p.z; }
        else { v[17] = p.x; v[18] = p.y; v[19] = p.z; }
        n += 3;
    }
    // O instante vem depois de tudo (como no treino: [p] e depois t).
    if (tempo)
    {
        if (n == 6) v[6] = tv;
        else if (n == 9) v[9] = tv;
        else if (n == 17) v[17] = tv;
        else v[20] = tv;
    }
}

uint ncanais() { return (primeiro ? 6 : 17) + (anterior ? 3 : 0) + (tempo ? 1 : 0); }

// Uma posição da entrada da escala lida do tamanho de trabalho (bilinear como o
// F.interpolate do PyTorch, align_corners=False, sem antisserrilhado).
void reduzido(uint x, uint y, out float v[21])
{
    if (s == 1) { canais(x, y, v); return; }
    float sx = max((x + 0.5) * s - 0.5, 0.0), sy = max((y + 0.5) * s - 0.5, 0.0);
    uint x0 = (uint)sx, y0 = (uint)sy;
    float lx = sx - x0, ly = sy - y0;
    uint x1 = min(x0 + 1, W - 1), y1 = min(y0 + 1, H - 1);
    float a[21], b[21], c[21], d[21];
    canais(x0, y0, a); canais(x1, y0, b); canais(x0, y1, c); canais(x1, y1, d);
    [unroll] for (uint z = 0; z < 21; z++)
        v[z] = (a[z] * (1 - lx) + b[z] * lx) * (1 - ly) + (c[z] * (1 - lx) + d[z] * lx) * ly;
}

// 1) Entrada de uma escala: dois pixels vizinhos por thread (um uint por canal).
[numthreads(8, 8, 1)]
void entrada(uint3 t : SV_DispatchThreadID)
{
    uint x = t.x * 2, y = t.y;
    if (x >= w || y >= h) return;
    float v0[21], v1[21];
    reduzido(x, y, v0);
    reduzido(x + 1, y, v1);
    uint n = ncanais();
    for (uint z = 0; z < n; z++)
    {
        uint i = z * w * h + y * w + x;
        XH.Store((i >> 1) * 4, f32tof16(v0[z]) | (f32tof16(v1[z]) << 16));
    }
}

// 2) Soma a saída do bloco (ampliada) ao movimento e à máscara.
[numthreads(8, 8, 1)]
void soma(uint3 t : SV_DispatchThreadID)
{
    uint X = t.x, Y = t.y;
    if (X >= W || Y >= H) return;
    float e = 2.0 * s;
    float sx = max((X + 0.5) / e - 0.5, 0.0), sy = max((Y + 0.5) / e - 0.5, 0.0);
    uint x0 = (uint)sx, y0 = (uint)sy;
    float lx = sx - x0, ly = sy - y0;
    uint x1 = min(x0 + 1, ow - 1), y1 = min(y0 + 1, oh - 1);
    uint i = Y * W + X;
    [unroll] for (uint c = 0; c < 5; c++)
    {
        uint pl = c * ow * oh;
        float o = (ldh(OH, pl + y0 * ow + x0) * (1 - lx) + ldh(OH, pl + y0 * ow + x1) * lx) * (1 - ly)
                + (ldh(OH, pl + y1 * ow + x0) * (1 - lx) + ldh(OH, pl + y1 * ow + x1) * lx) * ly;
        if (c < 4)
        {
            o *= e;
            st(FL, c * W * H + i, primeiro ? o : ld(FL, c * W * H + i) + o);
        }
        else
            st(MK, i, primeiro ? o : ld(MK, i) + o);
    }
}

float sigm(float x) { return 1.0 / (1.0 + exp(-x)); }

// 3) Mistura de A e C puxados para o meio, e a entrada do acabamento:
//    a, c, wa, wc, mov/8, máscara (sigmoide), [p].
[numthreads(8, 8, 1)]
void mistura(uint3 t : SV_DispatchThreadID)
{
    uint x = t.x * 2, Y = t.y;
    if (x >= W || Y >= H) return;
    float v[2][21];
    [unroll] for (uint k = 0; k < 2; k++)
    {
        uint X = x + k, i = Y * W + X;
        float3 a = px(A, X, Y), c = px(C, X, Y);
        float f0 = ld(FL, i), f1 = ld(FL, W * H + i), f2 = ld(FL, 2 * W * H + i), f3 = ld(FL, 3 * W * H + i);
        float3 wa = amostra(A, X + f0, Y + f1), wc = amostra(C, X + f2, Y + f3);
        float m = sigm(ld(MK, i));
        float3 base = wa * m + wc * (1 - m);
        st(BF, i, base.x); st(BF, W * H + i, base.y); st(BF, 2 * W * H + i, base.z);
        float3 p = anterior ? px(P, X, Y) : float3(0, 0, 0);
        float q[21] = { a.x, a.y, a.z, c.x, c.y, c.z, wa.x, wa.y, wa.z, wc.x, wc.y, wc.z,
                        f0 / 8, f1 / 8, f2 / 8, f3 / 8, m, p.x, p.y, p.z, tv };
        // Sem o quadro anterior, o instante vem logo depois da máscara.
        if (!anterior) q[17] = tv;
        v[k] = q;
    }
    if (!refina) return;
    uint n = 17 + (anterior ? 3 : 0) + (tempo ? 1 : 0);
    for (uint z = 0; z < n; z++)
    {
        uint i = z * W * H + Y * W + x;
        XH.Store((i >> 1) * 4, f32tof16(v[0][z]) | (f32tof16(v[1][z]) << 16));
    }
}

// 4) Resultado: base + acabamento (tanh * 0.5), preso a [0, 1]. Fica no lugar da base.
[numthreads(8, 8, 1)]
void final_(uint3 t : SV_DispatchThreadID)
{
    uint X = t.x, Y = t.y;
    if (X >= W || Y >= H) return;
    uint i = Y * W + X;
    [unroll] for (uint c = 0; c < 3; c++)
    {
        float b = ld(BF, c * W * H + i);
        if (refina) b += tanh(ldh(OH, c * W * H + i)) * 0.5;
        st(BF, c * W * H + i, saturate(b));
    }
}
