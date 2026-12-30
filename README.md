<p align="center"><img src="extras/banner.svg" alt="ROCKSTCHE" width="720"></p>

# ROCKSTCHE · AMD Radeon e NVIDIA RTX

**Versão atual: 1.37.0** (29/12/2026) · [baixar o zip](../../releases/latest) · [o que mudou](#versões)

O ROCKSTCHE é um motor e um launcher para rodar no PC (Windows) **a sua própria cópia** de um jogo de Xbox Series X|S. O foco do projeto é deixar o jogo estável, com menos travadas e usando menos memória.

O motor é derivado do projeto **VIctory** (camada de compatibilidade de Xbox Series para PC) e segue a mesma licença, **GPL-3.0-or-later** (veja [LICENSE](LICENSE)).

> **Nenhum conteúdo de jogo vem aqui.** Este repositório e as releases não trazem arquivos do jogo, chaves nem saves. Você usa a sua própria instalação.

---

## Situação atual (dezembro de 2026)

| Item | Situação |
|---|---|
| **AMD Radeon** | Funcionando. RX 6000, RX 7000 e RX 9000, com FSR 4, FSR 3.1 ou XeSS. O motor novo da 1.37.0 foi jogado até agora numa RX 7800 XT e numa RX 9070 XT. |
| **NVIDIA RTX** | **Já roda, no mesmo motor e no mesmo launcher.** Confirmado numa RTX 3060 com DLSS, em partidas de cerca de 15 minutos na cidade, sem o jogo cair. Outros modelos e os recursos extras (geração DLSS, Ray Reconstruction, DLSS 5) ainda estão em ajustes e teste. |
| **Intel** | Não testada. |
| **Memória RAM** | O jogo usa cerca de 12 GB. 16 GB no PC é o mínimo; 32 GB dão mais folga. |
| **Memória de vídeo** | Cerca de 7 GB em 1080p e de 11 a 12 GB em 4K. Placas de 8 GB: prefira 1080p. |
| **Resolução** | 1920 × 1080, 2560 × 1440, 3440 × 1440 (ultrawide) e 3840 × 2160 (4K). |
| **Upscaler** | FSR 4, FSR 3.1, XeSS e DLSS (RTX), de Nativo a Ultra Desempenho, com a nova Ultra Qualidade (77%). |
| **Geração de quadros** | FSR 2×, XeSS 2×, DLSS (RTX) e Chimas Gen 2× e 3× (a IA do ROCKSTCHE, em teste). |
| **Estado** | Experimental. Jogável. |

### Desempenho medido

Médias sem geração de quadros, na cidade. O FPS sobe e desce conforme o lugar.

| PC | Imagem | FPS |
|---|---|---|
| RX 7800 XT 16 GB + Ryzen 7 9800X3D | 4K, com upscaler | cerca de 34 (25 a 52) |
| RX 7800 XT 16 GB + Ryzen 7 9800X3D | 3440 × 1440, FSR 4 Qualidade | 36 a 39 |
| RX 9070 XT | 3440 × 1440 nativo | cerca de 36 |
| RTX 3060 12 GB | 1080p, DLSS Equilíbrio, distância de desenho em 70% | cerca de 34 (23 a 54) |

### Problemas conhecidos

- **O FPS oscila** entre lugares leves e pesados, mais em processadores e placas intermediários. Estamos procurando a causa. Um limite de 30 FPS deixa o jogo mais regular.
- **RX 9000 com geração de quadros:** numa versão de teste o driver caiu ao ligar o gerador. A causa foi corrigida na 1.37.0, mas ainda falta a confirmação numa RX 9000. Se cair, deixe o gerador desligado e mande o log.
- O motor novo ainda não foi testado em RX 6000 nem em placas de 8 GB. Se ele não rodar bem no seu PC, a [1.36.4](../../releases/tag/v1.36.4) continua disponível.
- As sombras dos carros em movimento podem aparecer manchadas ou tremendo.
- Cercas, fios e grades finas podem ficar pontilhados com o FSR 4 e o XeSS. O FSR 3.1 deixa essas partes mais lisas.
- **Na primeira vez, preparar os shaders demora** (uns 10 minutos, mais num processador antigo). Isso se repete quando o motor ou o driver de vídeo muda.

---
## Requisitos

- **Windows 11** (o Windows 10 pode funcionar, mas não é testado).
- **Placa com DirectX 12 Ultimate** e driver atualizado: AMD Radeon RX 6000, RX 7000 ou RX 9000, ou NVIDIA GeForce RTX.
- **16 GB de RAM** ou mais.
- **Arquivo de paginação do Windows ligado**, de preferência num SSD.
- **SSD** para a pasta do ROCKSTCHE e para o jogo.
- As bibliotecas do Visual C++ e o DirectX 12 atualizado (Agility SDK) já vêm no zip.
- A sua própria instalação compatível do jogo, a pasta que tem `game_scarlett_master.exe`.

---

## Placas NVIDIA RTX

Não há mais um motor separado: o mesmo `ROCKSTCHE-motor.exe` serve para AMD e NVIDIA. Numa RTX, o DLSS já vem no zip e é o upscaler padrão. O resto é opcional e se baixa na aba **COMPONENTES**, que diz para quais placas cada item serve:

| Item | Para que serve |
|---|---|
| **Streamline** | Gerador de quadros DLSS (RTX 40 e 50) e NVIDIA Reflex |
| **Ray Reconstruction** | Limpa o granulado dos reflexos e das sombras com ray tracing |
| **Reflex Frame Warp** | A câmera responde mais rápido (experimental; já vem no zip) |
| **DLSS 5** | Iluminação por inteligência artificial. Usa muito a placa e a memória |
| **DLSS INT8** e **Liberador da geração DLSS** | Para RTX mais antigas. São feitos ou modificados por outros projetos, não pela NVIDIA. Baixe só se quiser |

Se testar numa RTX, conte como foi e mande o log (botão **Logs de erros**) com o modelo da placa e a versão do driver.

---

## Instalação (primeira vez)

1. Baixe o zip da última versão em [Releases](../../releases).
2. Extraia a pasta `ROCKSTCHE` inteira num SSD. Tudo o que vem nela precisa ficar junto.
3. Clique em **Pré-carregar shaders** antes da primeira partida (veja abaixo).
4. Abra o `ROCKSTCHE.exe`. O Windows pode avisar que o editor é desconhecido: clique em "Mais informações" e depois em "Executar assim mesmo".

---

## Como usar o launcher

Na primeira abertura, o launcher cria o atalho **ROCKSTCHE** na Área de Trabalho se ainda não houver um atalho com esse nome.

O launcher tem quatro abas no alto: **JOGAR**, **CONFIGURAÇÕES**, **PERFIS** e **COMPONENTES**. O botão **ABRIR JOGO** fica sempre embaixo, à direita, e a barra de baixo mostra o que aconteceu por último.

<p align="center"><img src="extras/launcher.png" alt="Aba Jogar do launcher ROCKSTCHE" width="720"></p>

### Aba Jogar

Embaixo da capa ficam quatro quadros. Cada um tem um atalho em laranja que leva à aba certa.

| Quadro | O que mostra |
|---|---|
| **Perfil de save** | Qual save o jogo vai usar, com a lista para trocar. **Gerenciar ›** abre a aba Perfis. |
| **Tela e renderização** | A renderização, a geração de quadros, o limite de FPS e a janela escolhidos. **Configurar ›** abre as configurações. |
| **Shaders e cache** | **Pré-carregar ›** monta todos os shaders antes de jogar, com todos os núcleos do processador e sem abrir o jogo, numa janela que mostra quantos já estão prontos e quantos faltam. Faça isso **antes da primeira partida** e depois de trocar de versão ou de driver. Com tudo pronto, o jogo chega ao menu em segundos. |
| **Pasta do jogo** | "Encontrada", em verde, com o caminho, ou "Não escolhida". **Alterar ›** abre a escolha da pasta. |

O botão ao lado de **ABRIR JOGO** cuida das atualizações. O launcher **não atualiza sozinho**: ele só confere se há versão nova, e quem decide é você.

- **Atualizar jogo (versão):** há uma versão nova. Clique, confirme, e ele baixa só o que mudou e abre de novo. Saves, perfis e configurações ficam como estão.
- **Jogo atualizado:** você já está na última versão.
- **Verificar atualização:** não deu para conferir (sem internet, por exemplo). Clique para tentar de novo.

**ABRIR JOGO** abre o jogo com a pasta e as configurações escolhidas. O launcher some enquanto você joga e volta quando o jogo fecha.

Dentro do jogo: **F10** abre as configurações do motor, **F3** mostra FPS, placa e processador (mais um toque abre o painel completo, e outro esconde) e **Alt + Enter** troca entre janela e tela cheia.

### Escolher a pasta do jogo (carregar o jogo no launcher)

1. Vá em **CONFIGURAÇÕES → Jogo e cache** (ou clique em **Alterar ›** na aba Jogar).
2. Em **Pasta do jogo**, clique em **Escolher pasta**.
3. Escolha a pasta da sua instalação, a que tem o arquivo `game_scarlett_master.exe`.
4. Aparece "Pasta do jogo salva.". A pasta fica lembrada para as próximas vezes.
5. Clique em **ABRIR JOGO**.

Se a pasta do ROCKSTCHE estiver dentro da pasta do jogo, ao lado do `game_scarlett_master.exe`, o launcher já acha o jogo sozinho.

### Importar save de outro launcher

Serve para continuar no ROCKSTCHE um jogo salvo em outro launcher ou port.

1. **Feche o jogo** (o launcher não deixa importar com o jogo aberto).
2. Na aba **PERFIS**, clique em **Importar save**. O save vai para o perfil em uso.
3. Escolha a pasta **`saves`** do outro launcher. Pode ser também a pasta de cima: o launcher procura até alguns níveis abaixo as pastas do save, que se chamam `Player~...`, `SARC...~...` e `SettingsProfileSettings~...`. Se houver mais de um save, ele usa o da pasta `saves` mais recente.
4. Confirme. Antes de copiar, o launcher guarda o save atual do ROCKSTCHE como backup, numa pasta `saves-backup-<data>-<hora>` ao lado dele.
5. Aparece "Save importado. Já pode abrir o jogo.".

Se algo der errado na cópia, o save anterior é mantido como estava. Para voltar a um backup, importe a pasta `saves-backup-...` do mesmo jeito.

### Perfis de save

Dá para ter vários saves (por exemplo, um para cada pessoa da casa) e trocar entre eles sem importar nada.

1. **Feche o jogo** (o launcher não deixa trocar com o jogo aberto).
2. Escolha o perfil na aba **PERFIS** ou no quadro **Perfil de save** da aba Jogar. A troca é na hora.
3. Para criar um perfil, clique em **Novo perfil** (aba Perfis) e digite o nome (até 24 letras ou números). Ele começa vazio: o jogo começa do zero, ou você usa **Importar save** com esse perfil escolhido.
4. **Abrir pasta dos saves** abre no Explorer a pasta do save em uso.

O zip traz um **save com 70% do jogo** só para testar, no perfil **perfil70**. O jogo sempre começa com o seu save (perfil **Principal**; sem save, do zero). Para testar o 70%, escolha o perfil70 na aba Jogar ou na aba Perfis, com o jogo fechado; para voltar, escolha Principal. O primeiro perfil, **Principal**, é o save que você já tinha. O save do perfil escolhido fica em `data\7952987A\saves`. Os outros ficam guardados em `data\7952987A\perfis\<nome>\saves` e voltam para o lugar quando você os escolhe.

### Aba Componentes

Mostra o que o ROCKSTCHE usa e o que falta no seu PC, com um botão para cada item. **Escanear de novo** confere tudo outra vez e **Baixar tudo que falta** baixa de uma vez.

| Item | O que é |
|---|---|
| **Motor ROCKSTCHE**, **DirectX 12 (Agility SDK)**, **SDL 3** (controles), **AMD FidelityFX**, **NVIDIA DLSS** e **Intel XeSS** | Os arquivos do pacote. Se algum faltar ou for de outra versão, **Baixar** e depois **Instalar** repõem só ele. |
| **Extras da NVIDIA** | Ray Reconstruction, Streamline, DLSS 5 e outros (veja [Placas NVIDIA RTX](#placas-nvidia-rtx)). São baixados da página de quem os publica e conferidos antes de entrar na pasta. |
| **Visual C++ 2015-2022** e **DirectX Runtime (junho de 2010)** | Opcionais: o motor não precisa deles, mas alguns mods e programas usam. O instalador é baixado da Microsoft e o Windows pede a sua confirmação. |
| **Driver da placa de vídeo** | Mostra a placa, a versão e a data do driver. **Abrir site** leva à página do fabricante. |

### Aba Configurações

À esquerda ficam as seções. Cada opção tem uma explicação curta, e embaixo o **Resumo ativo** mostra com o que o jogo vai abrir. A opção é salva na hora em que você troca e vale na próxima vez que clicar em **ABRIR JOGO**. Dentro do jogo, o **F10** muda as mesmas opções.

As opções do launcher e as do **F10** são as mesmas: o que você muda num aparece no outro.

| Seção | O que tem |
|---|---|
| **Tela e saída** | Perfil do console (Series X, Series S ou PlayStation 5 Pro), janela, monitor, limite de FPS, sincronização vertical, **Quadros regulares**, HDR e painel F3 |
| **Renderização** | Resolução, upscaler e a qualidade dele, nitidez, geração de quadros, AMD Anti-Lag 2, memória de texturas e **Placa e processador em paralelo** |
| **Imagem** | Texturas, distância de desenho, pessoas e carros na rua, reflexos, sombras, ray tracing, desfoques, filtros, bordas escuras e granulado |
| **NVIDIA RTX** | Reflex, Ray Reconstruction, Frame Warp, geração DLSS e DLSS 5 |
| **Controles** | Mouse, teclado, controle, DualSense e DualShock 4 |
| **Jogo e som** | Idioma, mod menu, primeira pessoa, som e clima |
| **Avançado** | Ajustes finos. Na dúvida, deixe no padrão |
| **Jogo e cache** | Pasta do jogo, preparar shaders, disco dos shaders, registros e **Verificar e corrigir** |

**Configurar para este PC:** o botão (na aba Jogar, embaixo da capa, e na aba Configurações) olha a placa, a memória, o processador e a tela e sugere as opções do launcher e do F10, com a meta de chegar perto de 30 FPS sem geração de quadros. Ele mostra tudo antes, só muda se você confirmar e dá para voltar atrás. Para placas mais fracas as sugestões ainda são estimativas.

**Placa e processador em paralelo:** deixa a placa fazer dois trabalhos ao mesmo tempo. Se o driver de vídeo cair, desligue.

**Limite acima de 60:** só aparece em monitor de mais de 60 Hz, ou com a sincronização vertical desligada no F10. No **Ilimitado** a placa trabalha e esquenta mais.

### Mod menu (Kerosene)

O mod menu **Kerosene** vem no pacote, **ligado por padrão** e em português. É só para o modo história.

- Abra no jogo com **F4** ou **RB + seta esquerda** no controle. Use **↑ / ↓** para navegar, **Enter** ou **A** para escolher e **Backspace** ou **B** para voltar.
- Com ele ligado, as setas do teclado ficam só para o menu. O direcional do jogo continua nas teclas **1 a 4**.
- Para desligar: **Configurações → Jogo e som → Mod Menu → Desligado**. Os seus outros mods continuam funcionando.
- Dinheiro, roupas e personagem podem ficar gravados no save. Guarde uma cópia antes de mexer.

O Kerosene e o ViceHook, que o carrega, são projetos de terceiros com licença própria (em `mods\Kerosene\licencas`).

### Modo espera (automático)

Enquanto o jogo está aberto, o launcher baixa a prioridade dos programas em segundo plano (navegadores, Steam, Epic, OneDrive, Teams, WhatsApp, Telegram, Discord, Spotify) e, a cada minuto, libera a memória parada de todos os outros programas abertos. **Nada é fechado.** Quando o jogo fecha, tudo volta ao normal. O Windows, o Explorer e o antivírus nunca são mexidos.

### Onde ficam os arquivos

Tudo fica em `%LOCALAPPDATA%\ScarlettPC` (cole isso na barra de endereços do Explorer):

| O quê | Onde |
|---|---|
| Saves | `data\7952987A\saves` |
| Saves dos outros perfis | `data\7952987A\perfis\<nome>\saves` |
| Perfil de save escolhido | `save-profile.txt` |
| Backups de save (do Importar save) | `data\7952987A\saves-backup-<data>-<hora>` |
| Pasta do jogo escolhida | `game-folder.txt` |
| Configurações de gráfico | `scarlett-pc-settings.txt` |
| Registros (logs) do motor e do modo espera | `logs` |

Os controles de teclado e mouse estão em [extras/GUIA-TECLADO-E-MOUSE.txt](extras/GUIA-TECLADO-E-MOUSE.txt).

### Dicas

- Feche os programas pesados que não estão na lista do modo espera antes de jogar.
- Em partidas longas, se o jogo começar a ficar mais lento, salve, feche e abra de novo.
- Se der algum problema, os registros em `%LOCALAPPDATA%\ScarlettPC\logs` ajudam a descobrir o motivo.

---

## O que vem no zip da release

| Arquivo ou pasta | O que é |
|---|---|
| `ROCKSTCHE.exe` | O launcher |
| `ROCKSTCHE-motor.exe` | O motor (o mesmo para AMD e NVIDIA) |
| `fidelityfx-fsr4\` | Bibliotecas AMD FidelityFX (FSR), com a licença da AMD |
| `dlss\` | NVIDIA DLSS, da NVIDIA Corporation, sem modificação (`dlss\LEIA-ME-DLSS.txt`). Não faz parte do ROCKSTCHE nem da GPL |
| `xess\` | Intel XeSS, com a licença da Intel |
| `sdl\` | SDL 3 (controles), com a licença dela |
| `mods\` | O mod menu Kerosene e o ViceHook, projetos de terceiros com licença própria |
| `chimasgen.bin` e `chimasgen-2x.bin` | Pesos da Chimas Gen, a geração de quadros própria do ROCKSTCHE (IA treinada com imagens do jogo; roda pelo DirectML do Windows) |
| `D3D12\` | Agility SDK da Microsoft (DirectX 12 atualizado, usado só pelo motor) |
| `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` | Bibliotecas do Visual C++ da Microsoft |
| `shader-replace\` | Shaders corrigidos que o motor usa no lugar de alguns do jogo |
| `save-70\` | Save com 70% do jogo, para testar (perfil `perfil70`) |
| `rockstche-marca.ico` | Ícone do ROCKSTCHE (o launcher usa na barra de título e na barra de tarefas; serve também para um atalho) |
| `fontes\` | Código-fonte do motor e do launcher, o mesmo deste repositório |
| `ABRIR-MODO-SEGURO.cmd` | Abre o jogo só com o básico, para quando ele cai ou pisca |
| `ABRIR-SEM-LAUNCHER.cmd` | Abre direto pelo motor e mostra o erro, se houver |
| `LEIA-ME.txt` e `GUIA-TECLADO-E-MOUSE.txt` | Instruções |

---

## Este repositório

| Pasta | Conteúdo |
|---|---|
| `motor/` | Código-fonte do motor (Rust) |
| `launcher/` | Código-fonte do launcher `ROCKSTCHE.exe` (C++) |
| `extras/` | Leia-me, guia de controles e banner |

Os executáveis, as DLLs e o save não ficam no repositório, só no zip das releases.

### Compilar o motor

1. Instale o Visual Studio com a carga **Desenvolvimento para desktop com C++**.
2. Instale o Rust: https://rustup.rs
3. Na pasta `motor`, rode:

```
cargo build --release --locked -p rockstche
```

4. Renomeie `target\release\rockstche.exe` para `ROCKSTCHE-motor.exe` e coloque-o ao lado do `ROCKSTCHE.exe`.

---

## O que o ROCKSTCHE traz

- **Motor novo (1.37.0), para AMD e NVIDIA,** derivado do VIctory. As origens de cada parte estão em [motor/ORIGENS.md](motor/ORIGENS.md).
- **Chimas Gen:** a geração de quadros própria, uma IA treinada só com imagens do jogo.
- **Shaders preparados antes de jogar,** com todos os núcleos do processador, para travar menos durante a partida.
- **F10 e F3 em português,** com visual próprio, filtros de imagem e as mesmas opções do launcher.
- **Launcher próprio,** com perfis de save, aba de componentes, "Configurar para este PC" e modo espera, que libera a memória dos outros programas enquanto o jogo roda.
- **Modo seguro e verificação de arquivos,** para descobrir por que o jogo não abre ou cai.

---

## Versões

O número da versão muda a cada atualização publicada: o do meio sobe quando há uma melhoria (1.1.0, 1.2.0...) e o último sobe numa correção pequena (1.1.1...). A versão também aparece na primeira linha do `LEIA-ME.txt` e no nome do zip.

<!-- versoes -->
- **1.37.0** (29/12/2026): Motor novo, o mesmo para AMD e NVIDIA. NVIDIA RTX: já roda, confirmado numa RTX 3060 com DLSS; outros modelos e os recursos extras (geração DLSS, Ray Reconstruction, Reflex, DLSS 5) ainda estão em ajustes e teste e se baixam na aba Componentes. SHADERS: o jogo prepara tudo de novo na primeira vez (uns 10 minutos, mais num processador antigo); uma janela mostra quanto falta. DESEMPENHO: numa RX 7800 XT em 4K a média ficou em cerca de 34 FPS, contra 28 a 30 da versão anterior, em trajetos diferentes. IMAGEM: menos granulado no asfalto, na pele e na sombra do cabelo em placas AMD; o fundo da cena ficou mais nítido. NOVO: Ultra Qualidade do upscaler, F10 em português e com mais opções, F3 simples e completo, launcher com as mesmas opções do F10. AINDA EM ABERTO: o FPS oscila entre lugares leves e pesados; as sombras dos carros em movimento podem aparecer manchadas ou tremendo; cercas e fios finos podem ficar pontilhados com FSR 4 e XeSS. Se o jogo cair, abra pelo ABRIR-MODO-SEGURO.cmd e mande o log.
- **1.36.4** (26/12/2026): Correções de imagem e menos trabalho para o processador. IMAGEM: as opções "bordas escuras" e "vinheta" do F10, quando desligadas, agora desligam de verdade; elas deixavam a parte de baixo da tela escura e falhas em blocos no céu. PLACAS AMD: em alguns casos o motor confundia o mapa com uma tela de carregamento e segurava por 60 quadros as luzes e sombras feitas por ray tracing; a regra foi corrigida. PROCESSADOR: a placa de vídeo passa a converter a maior parte das texturas novas, e o processador envia à placa só a parte dos dados que o jogo mudou, no lugar de copiar tudo a cada vez. TESTES: numa RX 7800 XT o jogo rodou certo em testes curtos e o FPS ficou igual, porque nela quem limita é a placa; o ganho, se houver, deve aparecer em PCs em que o processador é o limite. A regra nova do mapa passou nos testes automáticos, mas ainda não foi conferida jogando. O conjunto AINDA NÃO FOI TESTADO em RX 9000, em placas de 8 GB nem em NVIDIA. Se aparecer textura errada, se o jogo cair ou o driver de vídeo parar, abra pelo ABRIR-MODO-SEGURO.cmd, que desliga essas novidades, e mande o log. AINDA EM ABERTO: rastro nas sombras em movimento; e a opção "Reflexos com detalhe completo" do F10 pode deixar riscas e pontos coloridos nos carros, por enquanto deixe desligada. Quem já usa a 1.36.3 não prepara os shaders de novo. Saves e opções continuam como estão.
- **1.36.3** (25/12/2026): Volta dos ajustes da 1.36.0, agora com os defeitos dela corrigidos. IMPORTANTE: o jogo prepara os shaders de novo na primeira vez; pode levar vários minutos, espere terminar. TODAS AS PLACAS: sombras das luzes menos granuladas; o gerador de quadros não dá mais os saltos da imagem ao mexer a câmera; o rastro em blocos em 3440x1440 e 4K nativos continua corrigido. PLACAS AMD: o sol não apaga mais ao fechar o mapa, e parte dos cálculos dos shaders usa outro modo da placa. RX 7000 e anteriores: o gerador do FSR faz menos pontos brancos no cabelo. RX 9000: ajustes contra texturas granuladas e pontos brilhantes; o FSR 2x não desliga mais sozinho em alta velocidade, porque o gerador do FSR 4 não tem o defeito que pedia essa pausa; e o processador passa a escrever direto na memória da placa, como já era nas outras. TESTES: testado numa RX 7800 XT, em partida curta e sem ganho de FPS. O conjunto AINDA NÃO FOI TESTADO numa RX 9000, em placas de 8 GB nem em NVIDIA. Se o jogo cair ou o driver de vídeo parar, abra pelo ABRIR-MODO-SEGURO.cmd e mande o log. AINDA EM ABERTO: a opção "Reflexos com detalhe completo" do F10 pode deixar riscas e pontos coloridos nos carros; por enquanto, deixe desligada. Saves e opções continuam como estão.
- **1.36.2** (25/12/2026): Corrige o rastro em blocos que aparecia no chão, nos objetos e nos personagens, em áreas de sombra, ao jogar em 3440x1440 ou 4K com o upscaler em Nativo (100%). A luz indireta não era calculada na parte de baixo da tela nessas resoluções. Vale para todas as placas. O resto do motor é igual ao da 1.36.1. SHADERS: não precisa preparar de novo. FPS: em 3440x1440 e 4K nativos pode baixar um pouco, porque a tela inteira passa a ser calculada; em 1440p nativo ou menos, e em 4K Qualidade, não muda. AINDA EM ABERTO: a opção "Reflexos com detalhe completo" do F10 pode deixar riscas e pontos coloridos nos carros; por enquanto, deixe desligada. Em placas AMD, a luz do sol pode sumir por 1 ou 2 segundos ao fechar o mapa, e com a geração de quadros ligada a imagem pode dar saltos ao mexer a câmera. Saves e opções continuam como estão.
- **1.36.1** (25/12/2026): Volta ao motor da 1.35.1. Os ajustes da 1.36.0 (sombras das luzes e RX 9000) saíram por enquanto, porque apareceram problemas na imagem e eles precisam ser corrigidos com calma. O motor é o mesmo da 1.35.1, que aqui rodou uma partida de mais de 3 horas sem queda numa RX 7800 XT. AINDA EM ABERTO, também na 1.35.1: em placas AMD, a luz do sol pode sumir por 1 ou 2 segundos ao fechar o mapa; com a geração de quadros ligada, a imagem pode dar saltos ao mexer a câmera. SHADERS: quem estava na 1.36.0 pode ver o jogo preparar os shaders de novo uma vez; quem estava na 1.35.1 não precisa. Saves e opções continuam como estão.
- **1.36.0** (25/12/2026): Sombras corrigidas e novos ajustes para a RX 9070. TODAS AS PLACAS: as sombras das luzes podiam ficar granuladas, com pontinhos, porque duas partes do motor guardavam a sombra em formatos diferentes; corrigido, e no nosso teste numa RX 7800 XT elas melhoraram. RX 9070 e outras da série RX 9000: ajustes contra texturas granuladas, contra pontos brilhantes nos carros e na leitura dos dados do traçado de raios. Esses ajustes AINDA NÃO FORAM TESTADOS numa RX 9000: jogue e mande o log, principalmente se travar ou se o driver cair. PLACAS AMD: parte dos cálculos dos shaders usa outro modo da placa. O FPS ficou igual ao da 1.35.1 na RX 7800 XT. NVIDIA e placas de 8 GB ainda sem teste nesta versão. Se algo ficar estranho, abra pelo ABRIR-MODO-SEGURO.cmd e mande o log. IMPORTANTE: o jogo prepara os shaders de novo na primeira vez; pode levar vários minutos, espere terminar.
- **1.35.1** (22/12/2026): Correções para a RX 9070 e a RX 9070 XT, uma queda corrigida e o Chimas Gen 3× em teste. PLACAS AMD: ao entrar na cidade, o traçado de raios espera os primeiros 60 quadros; a memória que o jogo libera continua valendo até a placa terminar de usar. RX 9070 e 9070 XT: a gravação direta na memória da placa fica desligada. TODAS AS PLACAS: um objeto com shader atrasado não congela mais o jogo, ele aparece um instante depois; e o jogo não fecha mais quando um script lê um objeto vazio, o que acontecia ao pedir um carro pelo celular. CHIMAS GEN 3× (teste): o nosso gerador de quadros agora também faz dois quadros para cada quadro do jogo; só liga se você escolher no launcher ou no F10; pode aparecer um rastro leve nos carros. O ABRIR-MODO-SEGURO.cmd foi corrigido: na série RX 9000 ele desligava um ajuste de que essas placas precisam. ATENÇÃO: ainda não pudemos testar numa RX 9070; o teste foi numa RX 7800 XT, com o mesmo FPS de antes. Se você tem uma dessas placas, conte como ficou e mande o log. O jogo não prepara os shaders de novo.
- **1.35.0** (22/12/2026): Fluidez e imagem. Quadros regulares: os quadros saem em intervalos mais iguais, e a direção fica mais lisa; desliga no F10 e não age com a geração de quadros ligada. Placas AMD: o Anti-Lag 2 vem ligado (o controle responde antes; também pausa com a geração de quadros) e a imagem do FSR ganha uma nitidez leve, que se muda no F10. Chão e ruas mais nítidos de longe, correção das manchas de farol na pista molhada e duas opções novas no F10: nitidez das texturas e reflexos com detalhe completo (este tira FPS e vem desligado). Launcher: na RX 9060 XT de 16 GB, o botão de configurar para este PC mantém as sombras altas do jogo; quem já usou deve clicar de novo. O FPS ficou igual ao da 1.34.0 num teste de 18 minutos numa RX 7800 XT; NVIDIA e placas de 8 GB ainda sem teste nesta versão, mande o log. Se algo ficar estranho, abra pelo ABRIR-MODO-SEGURO.cmd. IMPORTANTE: o jogo prepara os shaders de novo na primeira vez (cerca de 7 minutos no nosso teste), espere terminar.
- **1.34.0** (22/12/2026): Shaders: nas placas AMD, os trechos que se repetem chegam mais organizados ao driver. Num teste curto numa RX 7800 XT deu cerca de 2% a mais de FPS em cenas parecidas, ainda a confirmar em partidas longas. Em todas as placas, um grupo de cálculos não fica mais preso esperando dentro de uma repetição, o que podia travar a placa. RX 9000: novo cuidado com a memória das texturas quando a placa enche (ainda sem teste nessas placas; mande o log). Sombras com profundidade de 16 bits e ray tracing mais corretos. Filtros do F10 corrigidos para não realçar pontinhos na pele, na roupa e no chão. Launcher: a resolução e a qualidade do upscaler agora são duas listas separadas. IMPORTANTE: o jogo prepara os shaders de novo na primeira vez (cerca de 7 minutos no nosso teste), espere terminar.
- **1.33.2** (19/12/2026): O botão "Configurar para este PC" agora aparece também na tela inicial do launcher, logo abaixo do logo. Ele olha a placa, a memória, o processador e a tela, sugere as opções e só muda se você confirmar. O motor é o mesmo da 1.33.1 e ninguém precisa preparar os shaders de novo.
- **1.33.1** (19/12/2026): Corrige o erro 0x00000065 ao abrir o jogo, em que ele fechava na primeira tentativa e só abria na segunda. O motor escrevia avisos num console que já tinha sido fechado. Ninguém precisa preparar os shaders de novo.
- **1.33.0** (19/12/2026): Menos travadas na cidade: na mesma máquina, duas partidas de 29 minutos foram de 20 travadas para 7. Novo: o motor mede se quem está no limite é a placa ou o processador e, se a placa estiver no limite e sobrar processador, liga sozinho na próxima abertura um modo em que os dois trabalham em paralelo (cerca de 2% mais FPS numa RX 7800 XT; nas outras placas ainda em teste, e se uma partida cair ele volta ao normal sozinho; para ligar já na primeira partida ou desligar: Configurações → Renderização). Limite de FPS com 120 e Ilimitado, no launcher e no F10 (o jogo parava em 60; para passar disso, o monitor precisa ter mais de 60 Hz ou a sincronização vertical ficar desligada; conferido só no menu). Perfis Xbox Series S, Xbox Series X e PlayStation 5 Pro (Series S e PS5 Pro em teste). Botão "Configurar para este PC", que sugere as opções para a sua placa. Pequenos ganhos de processador nas texturas. Ninguém precisa preparar os shaders de novo.
- **1.32.2** (19/12/2026): Placas de 12 e 16 GB: o motor deixa menos memória da placa vazia e parada, sem mexer na imagem. Numa RX 7800 XT de 16 GB, depois de umas 2 horas de jogo a memória enchia e o FPS despencava de 32 para 12. Com a correção, numa partida de quase 30 minutos a memória ficou abaixo do limite e isso não voltou; ainda falta confirmar em partidas mais longas. Também protege melhor partes do ray tracing e da imagem para não saírem da placa, em todas as placas. Ainda podem acontecer travadas curtas ao carregar partes novas da cidade. Quem já usa a 1.31.0 ou mais nova não precisa preparar os shaders de novo. Para atualizar: botão Atualizar jogo no launcher.
- **1.32.1** (18/12/2026): No launcher, a opção de upscaler que se chamava FSR (AMD e outras) agora se chama FSR 4, para não confundir com a nova FSR 3.1. Só o nome mudou: o motor é o mesmo da 1.32.0 e não é preciso preparar os shaders de novo.
- **1.32.0** (18/12/2026): Placas com menos de 10 GB de memória (RX 7600, RX 6600 e parecidas): o motor deixa bem menos memória da placa vazia e parada, sem mexer na imagem. No teste, simulando 8 GB numa placa maior em 1080p, foram cerca de 450 MB a menos. A ideia é evitar que o FPS despenque depois de um tempo de jogo, mas ainda falta confirmar em placas de 8 GB de verdade: se a sua é assim, conte como ficou e mande o log. Liga sozinho, não precisa escolher nada. Novo no launcher: em Configurações > Renderização > Upscaler, a opção "FSR 3.1 (mais FPS, imagem menos limpa)". Num teste em 4K Desempenho numa RX 7800 XT, o FPS foi de 32 para 36. O padrão continua o FSR de antes. Launcher: corrigido o aviso de atualização, que às vezes dizia que não conseguiu verificar. Quem já estava na 1.31.0 não precisa preparar os shaders de novo. Se algo piorar, abra pelo ABRIR-MODO-SEGURO.cmd, que também desliga a novidade das placas de 8 GB, e mande o log. AMD funcionando, NVIDIA em ajustes e teste.
- **1.31.0** (18/12/2026): Mais FPS: em teste numa RX 7800 XT, a média sem gerador de quadros subiu de cerca de 32 para 35 FPS (cenas pesadas de 29 para 31), com menos peso no processador por quadro (bom para placas como a RX 9060 XT em 1080p). Placas de 8 GB: o motor para de guardar pipelines antigas quando a placa chega a 60% da memória. O salvamento do jogo agora acontece em segundo plano, sem travar. XeSS FG de volta (2x/3x/4x com XeLL), escolhido no launcher ou no F10; com ele some a falha do FSR ao acelerar o carro. Correção: o XeSS escolhido no F10 virava FSR 3 ao reabrir. FSR FG e Chimas Gen pausam em alta velocidade para não deformar a imagem, e o contador mostra "pausado (velocidade)". NVIDIA: correção de objetos pretos ou piscando e de sombras. Placas AMD: proteção extra contra a queda do driver (0x887A0006) ao entrar na cidade. Controles pelo SDL3 (opcional, F10 > DualSense > Outros controles). Na primeira abertura os shaders são preparados de novo uma vez. AMD funcionando, NVIDIA em ajustes e teste.
- **1.30.0** (17/12/2026): Menu F10 refeito: todas as abas, com as opções à direita, e só muda a que você escolher. Aba completa do controle DualSense (força e tipo dos gatilhos, vibração, zona morta, luz e botões na tela) e sincronização vertical. Placas RX 6000 e RX 9000: correção para a queda do driver (0x887A0006) ao entrar na cidade. Ela funcionou nos meus testes, mas ainda falta confirmar em mais placas: se a sua caía, conte como ficou. Vidros e lâmpadas podem aparecer um pouco mais claros nessas placas. Placas RX 9000: contas rápidas nos shaders ligadas, para tentar ganhar FPS. É novo e ainda está em teste nessas placas: se aparecerem manchas pretas, abra pelo ABRIR-MODO-SEGURO.cmd e mande o log. Placas com pouca memória: o motor empresta menos memória para as texturas quando a placa está cheia. Quem já estava na 1.29.0 não precisa preparar todos os shaders de novo: em RX 6000 uma parte é refeita na primeira vez, e em RX 9000 todos são refeitos uma vez. Dica: se a imagem tremer só em movimento numa tela de 60 Hz, ponha no F10 o limite em 30 e a geração de quadros em 2x. AMD funcionando, NVIDIA em ajustes e teste.
- **1.29.0** (15/12/2026): Menos travadas no mundo: o motor guarda blocos de memória da placa já prontos, em vez de parar o jogo para criar e apagar memória toda hora. Placas com menos de 10 GB também têm isso agora, com um ajuste próprio. Em placas AMD, o mundo carrega com mais folga quando você dirige rápido. Imagem: chão, ruas e plantas mais nítidos (filtro de texturas em 16x) e, em placas de 12 GB ou mais, as texturas boas aparecem mais longe. Quem já estava na 1.24.0 ou mais nova não precisa preparar os shaders de novo. Ainda pode travar ao carregar a cidade em alta velocidade: estou trabalhando nisso. O ajuste para placas com menos de 10 GB foi testado simulando 8 GB numa placa maior: se você tem uma placa assim, conte como ficou. Se o jogo piorar depois de atualizar, abra pelo ABRIR-MODO-SEGURO.cmd, que agora também desliga estas novidades, e mande o log. AMD funcionando, NVIDIA em ajustes e teste.
- **1.28.0** (15/12/2026): O launcher não abre mais a pergunta de atualização sozinho: agora quem decide é você. Novo botão na tela principal, ao lado de ABRIR JOGO: "Atualizar jogo" quando há versão nova (ele pergunta antes e baixa só o que mudou), "Jogo atualizado" quando você já está na última e "Verificar atualização" quando não deu para conferir. Saves, perfis e configurações ficam como estão. O motor não mudou: quem já estava na 1.24.0 ou mais nova não precisa preparar os shaders de novo. Quem está numa versão anterior ainda vê a pergunta antiga uma última vez.
- **1.27.0** (15/12/2026): O mod menu Kerosene agora vem no pacote, ligado por padrão e em português: F4 no jogo, ou RB + seta esquerda no controle. Só para o modo história. Com ele ligado, as setas do teclado ficam só para o menu (o direcional do jogo continua nas teclas 1 a 4). Para desligar: Configurações > Controles > Mod Menu > Desligado; os seus outros mods continuam funcionando. O motor não mudou: quem já estava na 1.24.0 ou mais nova não precisa preparar os shaders de novo. Guarde uma cópia do save antes de mexer em dinheiro, roupas ou personagem.
- **1.26.0** (15/12/2026): Duas melhorias no motor. 1) Escrita direta na memória da placa, sem a cópia do meio do caminho: liga sozinha com Windows 11 24H2 e Resizable BAR ligado. 2) Segunda fila de cálculo da placa: liga sozinha nas RX 7000, a família em que foi testada. As duas podem aliviar o processador nas cenas cheias; no nosso teste o ganho de FPS foi pequeno, e ele varia de PC para PC. Se o jogo passar a cair ou piscar, abra pelo novo ABRIR-MODO-SEGURO.cmd, que desliga as duas, e mande o log. Quem já está na 1.24.0 ou 1.25.0 não precisa recarregar os shaders. AMD funcionando, NVIDIA em ajustes e teste.
- **1.25.0** (15/12/2026): Nova aba COMPONENTES no launcher: mostra o que falta no seu PC (motor, DirectX 12, FSR, DLSS, XeSS, Visual C++, DirectX antigo e driver da placa), baixa e instala. O launcher e o F10 do jogo agora guardam a mesma escolha. Se o jogo fechar com erro, o launcher tenta dizer o motivo e o que fazer. A atualização tenta de novo se algum arquivo estiver preso e avisa se ficar pela metade. A rodinha do mouse não troca mais uma opção sem querer. Quem já está na 1.24.0 não precisa recarregar os shaders. Se a instalação de algum componente falhar, ou se o jogo não abrir depois de atualizar, mande o print da mensagem e o log. AMD funcionando, NVIDIA em ajustes e teste.
- **1.24.0** (14/12/2026): Mais uma melhora de desempenho: formas mais curtas de algumas contas nos shaders (máximo e mínimo, limites, seno e cosseno, meia precisão). É preciso recarregar os shaders.
- **1.23.0** (14/12/2026): Otimizador de shaders bem maior: no teste deu de 2 a 4 FPS a mais nas mesmas cenas. É preciso recarregar os shaders.
- **1.22.0** (14/12/2026): Melhora de desempenho e de FPS: os shaders agora usam matemática rápida (forma segura para AMD) e 163 shaders otimizados à mão. No teste deu de 1 a 3 FPS a mais nas mesmas cenas, com FPS mais estável. IMPORTANTE: é preciso recarregar os shaders. Em Configurações > Jogo e cache, use Preparar shaders antes de jogar (demora alguns minutos). O launcher mostra esse aviso uma vez ao atualizar. AMD funcionando, NVIDIA em ajustes e teste.
- **1.21.1** (12/12/2026): Correção para placas de 8 GB (RTX 3070, RX 7600 e parecidas): as texturas ficavam borradas ou sem carregar porque o motor separava só um terço da memória da placa para elas. Agora o automático usa metade da memória nessas placas (cerca de 3,6 GB). Nova opção no launcher, em Configurações: Memória de texturas. O padrão é Automático e mostra quanto a sua placa vai usar. Se as texturas ainda ficarem borradas, suba; se o jogo cair, desça. Placas de 12 GB ou mais continuam sem corte. AMD funcionando, NVIDIA em ajustes e teste.
- **1.21.0** (12/12/2026): 11 melhorias novas no motor: envio dividido para a placa, listas adiadas, interpolação de 16 bits correta, vigia da placa (fecha com diagnóstico em vez de congelar), números minúsculos tratados como no console (menos peso no processador), perfil da NVIDIA automático, e no F10 ao vivo: densidade de pedestres, densidade de trânsito e distância de desenho (padrão 100%). Opcionais: texturas mais nítidas com upscaler e retirar vinheta/bordas escuras/profundidade de campo/ondulação de calor. O launcher não trava mais enquanto baixa uma atualização (mostra a porcentagem). Baseado no VIctory.
- **1.20.0** (12/12/2026): Motor com 8 melhorias de desempenho: culling primeiro (menos texturas piscando), conversao de 16 bits mais leve nos shaders, contagem exata dos mesh shaders, menos copias de memoria sem mudanca, espera do processador mais leve, cache de shaders da NVIDIA mais leve, copias da placa em heaps compartilhados (menos travadas ao entrar no mundo) e quantidade de pedestres e carros ajustavel (ROCKSTCHE_CROWD e ROCKSTCHE_TRAFFIC em %, para PCs com processador fraco). Corrigido: com o Intel XeSS escolhido no launcher, o menu F10 agora mostra o XeSS em vez do Chimas Gen. Baseado no VIctory.
- **1.19.0** (11/12/2026): Melhorias de desempenho do motor: menos trabalho de CPU por quadro, leitura de arquivos mais rapida, traducao de shaders mais rapida e melhor uso da memoria em placas AMD com menos de 10 GB. Nova aba CONTROLES no F10: troque a tecla de cada botao com o jogo aberto (Enter troca, seta direita acrescenta, seta esquerda tira, R volta ao padrao). Na primeira abertura o cache de shaders e montado de novo uma vez: a tela inicial pode demorar alguns minutos.
- **1.18.0** (11/12/2026): Chimas Gen (teste): geracao de quadros propria do ROCKSTCHE, uma IA treinada so com imagens do jogo que cria um quadro entre dois (2x) com menos fantasma nas partes que se mexem, gastando cerca de 3,5 ms por quadro gerado. Para ligar: Configuracoes > Geracao de quadros > Chimas Gen (teste, IA propria), com um upscaler ligado; no jogo, F10 > Gerador de quadros troca entre ela e o FSR, e o F3 mostra Chimas Gen 2x e o tempo dela. Usa o DirectML do proprio Windows (nada para instalar); os pesos vem no arquivo chimasgen.bin. Se falhar, o motor volta sozinho aos quadros normais.
- **1.17.0** (10/12/2026): Launcher: nova opcao Comecar com (Mouse e teclado ou Controle) em Configuracoes > Controles; quem nunca escolheu responde ao clicar em Abrir jogo, entao quem nao tem controle nao fica mais sem teclado. O jogo agora sempre comeca do zero (perfil Principal); o save de 70% ficou so como perfil de teste perfil70, e Principal aparece sempre na lista para voltar. Sensibilidade do mouse de 0.1 a 6.0 no F10 (aba TELA, grupo MOUSE E TECLADO): camera, vertical, mirando, roleta de armas e inverter Y, valendo na hora; o launcher mostra o mesmo valor. Correcao: a sensibilidade antiga do launcher deixava o mouse no maximo.
- **1.16.0** (10/12/2026): Laboratorio Visual com 4 perfis (Iluminacao, Fotografico, Retratos e Somente detalhes, com cubos de cor treinados em fotos). Icones de botao agora seguem o ultimo aparelho usado: voltam para os do controle depois do teclado. Nova chave no F10 para desligar todo o ray tracing em PCs mais fracos. Launcher: em placas NVIDIA confere a memoria de shaders do driver (512 MB derruba o jogo com erro 0x887A0005) e corrige para 2048 MB com um clique em Verificar e corrigir. ABRIR-SEM-LAUNCHER agora usa a mesma pasta de dados e o FSR do launcher.
- **1.15.0** (09/12/2026): Partidas longas: o jogo reserva 8 GB de RAM para o Windows nao tirar memoria dele depois de 1 hora (travava e caia para 10 FPS). F10 > MELHORIAS: novo Perfil do Laboratorio Visual (Iluminacao ou Fotografico). Launcher: em Configuracoes > Jogo e cache da para escolher em qual disco ficam os shaders (e mover os que ja existem); o Verificar e corrigir agora baixa o pacote completo sozinho quando o download veio incompleto. RTX 20/30: escolher DLSS FG usa a geracao de quadros do FSR. O log agora diz por que o upscaler nao entrou.
- **1.14.1** (09/12/2026): Correcao para placas NVIDIA: as configuracoes de textura dos shaders ficam sempre na mesma ordem a cada abertura (antes, da segunda abertura em diante, podiam vir trocadas: sombras em blocos, texturas escuras, possivel queda). Os shaders da NVIDIA compilam de novo uma vez. Em placas AMD nada muda. Quem tiver queda na NVIDIA: coloque a linha RTCHE_JOGO_ROCKSTCHE_D3D12_DRED=1 no arquivo %LOCALAPPDATA%\ScarlettPC\scarlett-pc-settings.txt e mande o log da proxima queda.
- **1.14.0** (08/12/2026): Laboratorio Visual (teste) no menu F10, aba MELHORIAS: filtro de melhoria de imagem, de 0 (desligado, padrao) a 1. Correcao parcial do rastro de texturas em blocos e do brilho estourado em vidro e luzes (os shaders do vidro e das luzes voltaram ao jeito do motor antigo): o rastro diminuiu, ainda estamos procurando o resto. Geracao de quadros desligada no F10 tambem pausa o XeSS FG. Alguns shaders recompilam na primeira abertura.
- **1.13.1** (08/12/2026): Agora o pacote ja vem com as DLLs da Intel do XeSS (pasta xess, com a licenca da Intel): no launcher, Geracao de quadros, XeSS FG 2x/3x/4x (com XeLL) funciona direto. Quem tem a 1.13.0 recebe pelo launcher.
- **1.13.0** (08/12/2026): Motor novo, montado do zero sobre uma base mais nova (baseado no VIctory): correcoes de sombra, XeSS FG com XeLL no launcher (Geracao de quadros: XeSS FG 2x/3x/4x; as DLLs da Intel nao vem no pacote), F1 liga e desliga mouse e teclado, F6 solta o mouse, menu F10 em portugues com a opcao Menu em janela (aba IMAGEM), 1080 nativo agora aceita geracao de quadros, filtros sem amarelar a luz. A primeira abertura recompila todos os shaders (alguns minutos).
- **1.12.0** (08/12/2026): Novidades:
- Menu F10 novo, no estilo da tela de configuração do jogo: abas (Imagem, Desempenho, Tela, Melhorias, Avançado), setas para mudar os valores e descrição de cada opção.
- Botão "Restaurar padrão" no F10 (X no controle ou R no teclado): se você mexeu em algo e ficou ruim, ele volta tudo ao padrão (pergunta antes).
- As opções escolhidas no launcher agora também podem ser mudadas dentro do jogo pelo F10 e ficam guardadas para a próxima abertura.
- Aba MELHORIAS com filtros leves de imagem (menos de 1 ms): nitidez inteligente, vibrância, contraste e anti-faixas no céu. Vêm desligados.
- Ultrawide: a tela inicial e as telas de carregamento agora ocupam a tela toda (antes ficavam em 2/3 no canto).

Observação (problema conhecido): em algumas partidas aparecem pessoas invisíveis (elas existem e interagem, mas não são desenhadas). Já estou investigando e a correção vem numa próxima atualização.

Placas AMD: funcionando. Placas NVIDIA: em ajustes e teste (se o jogo cair, mande o log pelo botão Logs de erros do launcher).
- **1.11.2** (07/12/2026): Tira o perfil ultrawide e migra quem o selecionou para 2560 × 1440 na próxima abertura do jogo.
- **1.11.1** (07/12/2026): Convite para dar uma estrela a cada abertura. O launcher também cria o atalho do ROCKSTCHE quando ele estiver ausente.
- **1.11.0** (07/12/2026): segundo motor experimental para NVIDIA RTX, escolha automática da GPU, perfis UWQHD, controle no mod menu compatível e correção da busca por atualizações.
- **1.10.3** (07/12/2026): Inclui uma proteção de ray tracing voltada a quedas ao entrar no mundo em Radeon RX 6000. Validação em RX 6000 pendente. O launcher agora mostra o código quando o motor encerra com erro.
- **1.10.2** (07/12/2026): Corrige dois shaders de cálculo que podiam afetar o movimento da boca e das pálpebras.
- **1.10.1** (06/12/2026): Correção das quedas da placa de vídeo nas AMD RX 6000 (RX 6600 a 6950 XT): o jogo caía segundos depois de entrar no mundo, em cutscenes e em efeitos de dano. Só liga nas RX 6000; nas outras placas nada muda e o cache de shaders continua valendo.
- **1.10.0** (06/12/2026): Nova opção Upscaler (Configurações → Renderização): no Padrão, NVIDIA RTX usa DLSS e AMD continua com FSR. Geração de quadros DLSS (RTX 40/50, teste). O DLSS é o do próprio driver da NVIDIA. NVIDIA em ajustes e teste: quem tiver NVIDIA RTX, teste e mande o log (botão Logs de erros).
- **1.9.0** (06/12/2026): Novo Verificar e corrigir (Configurações → Jogo e cache): confere arquivos, pasta do jogo e ajustes do Windows; corrige sozinho o que for simples (arquivos faltando, pasta do jogo, Modo de Jogo, placa de alto desempenho em PCs com duas placas) e avisa o que precisa ser feito (Resizable BAR, driver, paginação).
- **1.8.0** (06/12/2026): Novo botão Verificar arquivos (Configurações → Jogo e cache): confere todos os arquivos do motor e baixa só o que faltar. O motor avisa em português quando falta a pasta D3D12 (erro D3D12SerializeVersionedRootSignature).
- **1.7.0** (06/12/2026): Mostrador de estrelas do GitHub no launcher e pedido de estrela; perfis de 1440p agora com o nome 2.5K; botão Logs de erros na tela principal; as mensagens de erro mostram a pasta dos logs.
- **1.6.0** (06/12/2026): O launcher agora se atualiza sozinho: ao abrir, ele confere se ha versao nova no GitHub e pergunta se quer atualizar (baixa so o que mudou; saves, perfis e configuracoes ficam como estao). Quem tem uma versao anterior precisa baixar este pacote completo uma ultima vez.
- **1.5.2** (06/12/2026): Perfil de save novo comeca do zero (antes entrava o save de 70%). O ABRIR-SEM-LAUNCHER.cmd agora grava o registro em ScarlettPC\logs\sem-launcher.log.
- **1.5.1** (05/12/2026): Se o jogo piscar e nao abrir pelo launcher: agora aparece um aviso com o motivo (tambem no log) e o novo ABRIR-SEM-LAUNCHER.cmd abre o motor direto. O LEIA-ME explica que numa instalacao nova a primeira partida monta os shaders sozinha.
- **1.5.0** (05/12/2026): Menu F10 com visual novo (ROCKSTCHE no titulo, destaque na opcao escolhida). Nova opcao Mod Menu (teste) em Configuracoes > Controles: o mod menu nao vem no pacote, precisa estar instalado na pasta do jogo; com ele ligado as setas ficam so para o menu.
- **1.4.2** (05/12/2026): Teclado: W acelera e S freia e da re no carro (antes eram X e Z).
- **1.4.1** (05/12/2026): Corrige a água: vista de cima, o fundo e o que fica embaixo da superfície não bugam mais, e com a câmera dentro da água a tela não fica mais preta. Dica: no AMD Adrenalin, no perfil do ROCKSTCHE-motor, deixe desligados o Upscaling do AMD FSR (ele troca o FSR que vem no pacote) e o Radeon Anti-Lag.
- **1.4.0** (05/12/2026): Motor novo, também baseado no VIctory. RAM: cerca de 12 GB em uso no jogo (antes ~25 GB), e só ~1 GB da placa vai para a RAM do PC. Menos travadas: em 10 min em 4K, 9 quadros acima de 100 ms (antes 30), com 21-22 FPS estáveis numa RX 7800 XT. Pré-carregar shaders de verdade: monta as mais de 97 mil pipelines com todos os núcleos, sem abrir o jogo, e depois o jogo chega ao menu em segundos (na primeira vez demora mais). Painel de desempenho no F3 com visual novo; configurações do motor no F10. Perfis 4K (1440p → 4K e 1080p → 4K). O modo espera libera a memória dos outros programas enquanto o jogo roda. Vem um save de 70% para testar (perfil perfil70).
- **1.3.0** (05/12/2026): Launcher novo com abas JOGAR, CONFIGURAÇÕES e PERFIS, capa nova e opções com explicação em português: tela, renderização, geração de quadros, mouse, pasta do jogo, shaders e logs. Cada opção é salva na hora e o resumo mostra com o que o jogo vai abrir. O motor é o mesmo da 1.2.0.
- **1.2.0** (04/12/2026): O motor vê quantas threads o processador tem e usa a maior parte delas: metade traduz os comandos de desenho, um quarto cuida do terreno, e com 12 threads ou mais as threads de apoio ganham prioridade e dois quadros são preparados com antecedência. Num teste, jogar com menos threads derrubou o FPS. O aplicar-ajustes.cmd passou a ser opcional.
- **1.1.0** (04/12/2026): Menos memória: quando a placa enche, o motor solta primeiro as texturas dos blocos mais vazios e para de soltar e recarregar as mesmas texturas sem parar (num teste de 43 min, a troca caiu de ~40 GB para ~5 GB e a parte da placa guardada na RAM do PC caiu cerca de 25%). Launcher com perfis de save: vários saves e troca na tela inicial, sem importar nada. Ainda em teste em partidas longas; a 1.0.1 continua disponível nas releases.
- **1.0.1** (04/12/2026): Launcher com visual novo: título e marca nas cores do ROCKSTCHE, botões com efeito ao passar o mouse, barra de título escura e ícone próprio.
- **1.0.0** (04/12/2026): primeira versão pública.

---

## Licença

- Motor e launcher: **GPL-3.0-or-later** ([LICENSE](LICENSE)). Quem distribuir uma versão modificada precisa distribuir também o código-fonte.
- O motor é derivado do VIctory e segue a mesma licença. Os avisos de autoria estão em [motor/ORIGENS.md](motor/ORIGENS.md).
- AMD FidelityFX: licença da AMD, incluída no zip.
- NVIDIA DLSS (pasta `dlss`): arquivos da NVIDIA Corporation, sem modificação, sob a [licença do NVIDIA DLSS SDK](https://github.com/NVIDIA/DLSS/blob/main/LICENSE.txt), não sob a GPL. Este programa usa a tecnologia NVIDIA DLSS. NVIDIA, RTX e DLSS são marcas registradas da NVIDIA Corporation.
