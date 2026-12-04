<p align="center"><img src="extras/banner.svg" alt="ROCKSTCHE" width="720"></p>

# ROCKSTCHE · AMD Radeon

O ROCKSTCHE é um motor e um launcher para rodar no PC (Windows) **a sua própria cópia** de um jogo de Xbox Series X|S. O foco do projeto é deixar o jogo estável, com menos travadas e usando menos memória.

O motor é derivado do projeto **VIctory** (camada de compatibilidade de Xbox Series para PC) e segue a mesma licença, **GPL-3.0-or-later** (veja [LICENSE](LICENSE)).

> **Nenhum conteúdo de jogo vem aqui.** Este repositório e as releases não trazem arquivos do jogo, chaves nem saves. Você usa a sua própria instalação.

---

## Situação atual (dezembro de 2026)

| | |
|---|---|
| **Placa de vídeo** | **Otimizado apenas para AMD Radeon** (RDNA2, RDNA3 e RDNA4). NVIDIA e Intel **não são suportadas** por enquanto. |
| **Memória RAM** | **No momento, pede 32 GB.** Com 16 GB o jogo abre, mas trava bastante. A redução de memória é o trabalho em andamento. |
| **Memória de vídeo** | 16 GB recomendados. Com menos, o motor joga mais coisa para a RAM e trava mais. |
| **Resolução** | Testado em 1440p nativo e com FSR 4. |
| **Desempenho de referência** | Ryzen 7 9800X3D + RX 7800 XT 16 GB + 32 GB DDR5, 1440p: cerca de 20 a 25 FPS, sem device-lost em partidas de mais de 1h30. |
| **Estado** | Experimental. Jogável, mas com os problemas listados abaixo. |

### Problemas conhecidos

- **A memória cresce com o tempo de jogo.** Depois de 40-50 minutos, o uso de RAM e de VRAM aumenta e o FPS pode cair de ~25 para ~18. Fechar e abrir o jogo de novo resolve na hora. É o principal foco de trabalho agora.
- **Neblina azul com pontos brancos** dentro de algumas lojas e academias **de dia** (à noite não aparece). É um defeito de desenho do efeito de luz e ainda não foi resolvido.
- **Travadas na primeira vez que se visita um lugar,** enquanto os shaders são montados. Da segunda vez em diante fica mais liso. Use "Pré-carregar shaders" antes da primeira partida.
- De vez em quando: rostos de NPC com aparência "pintada" e vértices piscando por um instante em algum veículo.

---

## Requisitos

- **Windows 11** (o Windows 10 pode funcionar, mas não é testado).
- **Placa AMD Radeon** com DirectX 12 Ultimate (Shader Model 6.6 e mesh shaders): RX 6000, RX 7000 ou RX 9000, com o **driver AMD Adrenalin atualizado**.
- **32 GB de RAM** (veja "Situação atual").
- **Arquivo de paginação do Windows ligado**, de preferência num SSD.
- **SSD** para a pasta do ROCKSTCHE e para o jogo.
- **Microsoft Visual C++ Redistributable 2015-2022 (x64).** A maioria dos PCs já tem. Se aparecer erro de `VCRUNTIME140.dll` ou `MSVCP140.dll`, instale pelo site da Microsoft.
- A sua própria instalação compatível do jogo, a pasta que tem `game_scarlett_master.exe`.

---

## Como usar

1. Baixe o zip da última versão em [Releases](../../releases) e extraia a pasta `ROCKSTCHE` inteira num SSD.
2. Dê dois cliques em `aplicar-ajustes.cmd` (só na primeira vez). Ele liga os ajustes que reduzem as travadas. Para desfazer, use `remover-ajustes.cmd`.
3. Abra `ROCKSTCHE.exe`, entre em **Configurações** e clique em **Escolher pasta**. Escolha a pasta da sua instalação, a que tem `game_scarlett_master.exe`.
4. Antes da primeira partida, aperte **Pré-carregar shaders** e espere terminar (alguns minutos).
5. Clique em **Voltar** e em **Abrir jogo**. A pasta escolhida fica lembrada.

Os controles de teclado e mouse estão em [extras/GUIA-TECLADO-E-MOUSE.txt](extras/GUIA-TECLADO-E-MOUSE.txt).

### Dicas

- Feche navegadores e outros programas pesados antes de jogar. O launcher já pausa alguns sozinho.
- Em partidas longas, se o jogo começar a ficar mais lento, salve, feche e abra de novo.

---

## O que vem no zip da release

| Arquivo ou pasta | O que é |
|---|---|
| `ROCKSTCHE.exe` | O launcher |
| `ROCKSTCHE-motor.exe` | O motor |
| `fidelityfx\` e `fidelityfx-fsr4\` | Bibliotecas AMD FidelityFX (FSR), com a licença da AMD em cada pasta |
| `aplicar-ajustes.cmd` / `remover-ajustes.cmd` | Ligam e desligam os ajustes de desempenho (variáveis de ambiente do seu usuário do Windows) |
| `fontes\` | Código-fonte do motor e do launcher, o mesmo deste repositório |
| `LEIA-ME.txt` e `GUIA-TECLADO-E-MOUSE.txt` | Instruções |

---

## Este repositório

| Pasta | Conteúdo |
|---|---|
| `motor/` | Código-fonte do motor (Rust) |
| `launcher/` | Código-fonte do launcher `ROCKSTCHE.exe` (C++) |
| `extras/` | Leia-me, guia de controles, scripts de ajuste e banner |

Os executáveis e as DLLs da AMD não ficam no repositório, só no zip das releases.

### Compilar o motor

1. Instale o Visual Studio com a carga **Desenvolvimento para desktop com C++**.
2. Instale o Rust: https://rustup.rs
3. Na pasta `motor`, rode:

```
cargo build --release --locked -p victory
```

4. Renomeie `target\release\victory.exe` para `ROCKSTCHE-motor.exe` e coloque-o ao lado do `ROCKSTCHE.exe`.

---

## O que o ROCKSTCHE mudou no motor

- **Ritmo de quadros:** menos travadas na montagem de shaders e no envio de trabalho para a placa.
- **Texturas:** pool de memória de vídeo com blocos separados por tamanho, para reduzir buracos e o crescimento do pool.
- **Memória:** cópias de memória do jogo que ficam paradas saem da placa e da RAM. As que o jogo usa muito ficam na placa quando há espaço.
- **Launcher próprio,** em português, com pré-carregamento de shaders e pausa de programas em segundo plano.

O trabalho em andamento é reduzir o uso de RAM, para rodar bem em PCs de 16 GB.

---

## Licença

- Motor e launcher: **GPL-3.0-or-later** ([LICENSE](LICENSE)). Quem distribuir uma versão modificada precisa distribuir também o código-fonte.
- Partes portadas de outros projetos mantêm o aviso de licença no próprio arquivo.
- AMD FidelityFX: licença da AMD, incluída no zip.
