// Chimas Gen (`chimasfg.rs`): da imagem do jogo para o tamanho de trabalho da rede,
// e do resultado da rede de volta para o tamanho da tela.

cbuffer K : register(b0)
{
    uint Wf, Hf;      // imagem do jogo
    uint w, h;        // tamanho de trabalho da rede
    uint zerar;       // reduzir: 1 = sem história (A e P recebem este quadro também)
    uint refina;      // compor: 1 = há acabamento
};

Texture2D<float4> TC : register(t0);    // o quadro novo (C)
Texture2D<float4> TA : register(t1);    // o quadro antes dele (A), em tamanho cheio
RWTexture2D<float4> SAI : register(u0); // o quadro gerado

// reduzir: u1 = C, u2 = A, u3 = P (float, 3 x h x w)
// compor:  u1 = movimento (4 x h x w), u2 = máscara (h x w), u3 = acabamento (FP16, 3 x h x w)
RWByteAddressBuffer B1 : register(u1);
RWByteAddressBuffer B2 : register(u2);
RWByteAddressBuffer B3 : register(u3);

float ld(RWByteAddressBuffer b, uint i) { return asfloat(b.Load(i * 4)); }
void st(RWByteAddressBuffer b, uint i, float v) { b.Store(i * 4, asuint(v)); }
float ldh(RWByteAddressBuffer b, uint i)
{
    uint v = b.Load((i >> 1) * 4);
    return f16tof32((i & 1) ? (v >> 16) : (v & 0xffff));
}

// Média da área da tela que cai num pixel de trabalho (como a redução por área do treino).
[numthreads(8, 8, 1)]
void reduzir(uint3 t : SV_DispatchThreadID)
{
    uint x = t.x, y = t.y;
    if (x >= w || y >= h) return;
    uint x0 = x * Wf / w, x1 = max((x + 1) * Wf / w, x0 + 1);
    uint y0 = y * Hf / h, y1 = max((y + 1) * Hf / h, y0 + 1);
    float3 soma = 0;
    for (uint yy = y0; yy < y1; yy++)
        for (uint xx = x0; xx < x1; xx++)
            soma += saturate(TC.Load(int3(xx, yy, 0)).rgb);
    soma /= (float)((x1 - x0) * (y1 - y0));
    uint i = y * w + x;
    [unroll] for (uint c = 0; c < 3; c++)
    {
        st(B1, c * w * h + i, soma[c]);
        if (zerar) { st(B2, c * w * h + i, soma[c]); st(B3, c * w * h + i, soma[c]); }
    }
}

float3 bilinear(Texture2D<float4> img, float x, float y)
{
    x = clamp(x, 0.0, Wf - 1.0);
    y = clamp(y, 0.0, Hf - 1.0);
    float x0 = floor(x), y0 = floor(y);
    float lx = x - x0, ly = y - y0;
    int ix0 = (int)x0, iy0 = (int)y0;
    int ix1 = min(ix0 + 1, (int)Wf - 1), iy1 = min(iy0 + 1, (int)Hf - 1);
    float3 a = img.Load(int3(ix0, iy0, 0)).rgb, b = img.Load(int3(ix1, iy0, 0)).rgb;
    float3 c = img.Load(int3(ix0, iy1, 0)).rgb, d = img.Load(int3(ix1, iy1, 0)).rgb;
    return (a * (1 - lx) + b * lx) * (1 - ly) + (c * (1 - lx) + d * lx) * ly;
}

float sigm(float x) { return 1.0 / (1.0 + exp(-x)); }

// O quadro do meio em tamanho cheio: movimento, máscara e acabamento da rede
// ampliados; A e C puxados para o meio na resolução da tela.
[numthreads(8, 8, 1)]
void compor(uint3 t : SV_DispatchThreadID)
{
    uint X = t.x, Y = t.y;
    if (X >= Wf || Y >= Hf) return;
    float sx = (float)w / Wf, sy = (float)h / Hf;
    float u = clamp((X + 0.5) * sx - 0.5, 0.0, w - 1.0), v = clamp((Y + 0.5) * sy - 0.5, 0.0, h - 1.0);
    uint u0 = (uint)u, v0 = (uint)v;
    uint u1 = min(u0 + 1, w - 1), v1 = min(v0 + 1, h - 1);
    float lu = u - u0, lv = v - v0;
    float k00 = (1 - lu) * (1 - lv), k10 = lu * (1 - lv), k01 = (1 - lu) * lv, k11 = lu * lv;
    uint i00 = v0 * w + u0, i10 = v0 * w + u1, i01 = v1 * w + u0, i11 = v1 * w + u1;
    uint n = w * h;
    float f[4];
    [unroll] for (uint c = 0; c < 4; c++)
        f[c] = ld(B1, c * n + i00) * k00 + ld(B1, c * n + i10) * k10 + ld(B1, c * n + i01) * k01 + ld(B1, c * n + i11) * k11;
    float mk = ld(B2, i00) * k00 + ld(B2, i10) * k10 + ld(B2, i01) * k01 + ld(B2, i11) * k11;
    float ex = Wf / (float)w, ey = Hf / (float)h;
    float3 wa = bilinear(TA, X + f[0] * ex, Y + f[1] * ey);
    float3 wc = bilinear(TC, X + f[2] * ex, Y + f[3] * ey);
    float m = sigm(mk);
    float3 o = wa * m + wc * (1 - m);
    if (refina)
    {
        float3 r;
        [unroll] for (uint c = 0; c < 3; c++)
            r[c] = ldh(B3, c * n + i00) * k00 + ldh(B3, c * n + i10) * k10 + ldh(B3, c * n + i01) * k01 + ldh(B3, c * n + i11) * k11;
        o += tanh(r) * 0.5;
    }
    SAI[uint2(X, Y)] = float4(saturate(o), 1);
}
