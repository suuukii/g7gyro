# Passagem para quem continua o projeto

Estado em 2026-12-15, quando o desenvolvimento passou do Mac para o Windows. Para o agente: leia isto,
depois [PROTOCOL.md](PROTOCOL.md) e `reports/latest.md`. Atualize ou apague este arquivo quando ele envelhecer.

## Onde estamos

| Parte | Estado |
|---|---|
| Leitura do IMU no dongle (`105E`) | ✅ 62,5 Hz, nenhuma perda em 10.952 amostras, com a janela em foco |
| Botões no XInput durante a sessão | ✅ continuam chegando |
| Retorno ao normal e convivência com o Nexus | ✅ no dongle |
| Eixos e escala (16 contagens/°/s) | ✅ medidos na ZZZ |
| Servidor DSU | ✅ com o cliente de teste; falta um emulador de verdade |
| **Leitura em segundo plano** | ✅ como `LocalSystem` (62,4 Hz, com movimento e botões no XInput); ❌ como usuário comum |
| Memória e CPU do serviço | ❌ 16,8 MB e 0,82% como serviço (metas: 8 MB e 0,5%) |
| Cabo (`105D`), inclinação do sensor (8,1°) | não testados |
| Serviço do Windows | ✅ instala, atualiza e remove; o Windows o inicia quando o controle conecta |
| Controle virtual (Steam Controller e DualSense) | ✅ no serviço, reconhecido pelo Windows e pela Steam; falta jogar |
| Janela (modo, ajustes, teste) e ícone com "Switch mode" | ✅ `g7gyro.exe`, instalado junto com o serviço |
| Vibração no controle real | ✅ com o teste da janela; gatilhos medidos no modo DualSense; falta confirmar num jogo |
| Bateria no controle virtual | enviada ao driver; falta confirmar o que a Steam mostra |
| Comandos duplicados | ✅ o serviço esconde o G7 como Xbox do XInput, do HID e da Steam (ver PROTOCOL.md); ❌ `Windows.Gaming.Input` ainda o lista; falta confirmar num jogo |
| Instalador | ✅ `installer/g7gyro.iss`, gerado por `scripts/build-release.ps1` e pelo GitHub a cada tag |

## O serviço

Aprovado pelo dono do projeto e instalado no PC dele em 2026-12-15. `g7gyro-svc --install` instala ou atualiza,
`--uninstall` remove; os dois exigem administrador. Feche o ícone antes de atualizar. O log e as medições da última
sessão ficam em `C:\Program Files\g7gyro`. Instalar, iniciar, parar, atualizar e remover foram testados no Windows 11.

## Próximo passo: ports nativos

O dono do projeto joga **ports nativos de jogos do Switch para PC**, e quase não usa emuladores. Esses ports
costumam ler o giroscópio pela SDL, que não fala DSU: a prioridade é o controle virtual com giroscópio.
**Pergunte antes de instalar qualquer driver.**

Depois: testar com um jogo em foco, repetir no cabo, fazer o giro de 360° na mesa e reduzir memória e CPU.

## Modos pedidos pelo dono do projeto (2026-12-15)

- **Steam:** emular um Steam Controller, com L4/R4/L5/R5 mapeáveis. Ver a pesquisa abaixo.
- **Ports nativos:** controle virtual com giroscópio que a SDL reconheça.
- **Emuladores:** o servidor DSU atual.
- **DualSense virtual:** recebe os efeitos de gatilho do PS5, a traduzir em vibração nos gatilhos do G7. Só
  este modo vibra os gatilhos; Steam e ports recebem apenas a vibração comum.
- **Janela e ícone:** pedidos e feitos em 2026-12-15. O ícone e a janela são processos separados, para a janela só
  gastar memória aberta (cerca de 118 MB privados; o ícone usa 2,3 MB e o serviço, 3,1 MB).
- **Liga e desliga sozinho:** o Windows inicia o serviço quando o controle conecta ao dongle, e ele sai 10 s depois que
  o controle some ou com o programa fechado. Ver "Saber se o controle está ligado" em [PROTOCOL.md](PROTOCOL.md).

### Controle virtual

Driver: [libvirtualgamepad](https://github.com/Nonary/libvirtualgamepad) 0.1.0-beta.11, que o dono aceitou instalar em
2026-12-15 sabendo que a reação do Vanguard é desconhecida. `scripts/virtual-pad-driver.ps1 -Action
Install|Status|Remove` cuida do driver e do certificado. Ele não instala o driver de mouse de kernel do pacote.

O modo é trocado pela janela ou pelo ícone, e fica em `C:\Program Files\g7gyro\config.toml`:

```toml
mode = "steam"   # "ports" (DualShock 4), "emulators" (DSU) ou "dualsense"
```

- O crate `control` define o que a janela pode pedir ao serviço; `g7gyro-svc/src/remote.rs` atende.

- `virtual-pad/src/vhf.rs` fala com o driver, e `g7gyro-svc/src/pad.rs` liga e desliga o controle.
- **Jogos da Riot:** com um deles, o Riot Client ou `vgc.exe` aberto, o controle virtual é desconectado. Não
  enfraqueça essa trava. [RELATORIO_RIOT.md](RELATORIO_RIOT.md) é o texto para o suporte; mantenha-o verdadeiro.
- **Medido em 2026-12-15:** a Steam abriu o `28DE:1302` como Steam Controller; o serviço copiou 1.588 amostras do
  controle real (dongle) sem perda, com 2,7% de um núcleo e 16,1 MB.
- **Falta:** jogar com ele; passar a vibração ao controle real (`VhfPad::feedback` já a lê) e confirmar num jogo que os comandos não chegam em dobro.
- `virtual-pad-test steam|dualsense|dualshock4` liga um controle com movimento simulado.

O servidor USB/IP do mesmo crate ficou de reserva, sem uso. **Não instale o usbip-win2 com o Vanguard no PC:** um
guia público usa USB/IP para contornar o bloqueio de entrada do Vanguard (RiotVanguard/Vanguard#70), e há um relato
aberto de três telas azuis com a 0.9.8.1 (usbip-win2#208), de causa não confirmada.

### Pesquisa do controle virtual (2026-12-15)

- **Steam Controller de 2026** (`28DE:1302`, "Triton" na SDL): uma interface HID, com giroscópio e L4/R4/L5/R5. O
  [HIDMaestro](https://github.com/hifihedgehog/HIDMaestro) (MIT) diz que a Steam aceita a cópia dele; o perfil
  `steam-controller-2` traz descritor e respostas, e usa USB/IP.
- **Escolhido:** libvirtualgamepad (MIT, beta), um driver em modo usuário sobre o VHF do Windows. O usbip-win2 (BSD-2,
  assinado, de kernel) foi descartado pelo risco acima.
- **Alternativa:** SDK do HIDMaestro. Exige .NET; o driver dele em modo usuário instala um certificado próprio nas
  raízes confiáveis, e mesmo assim o Steam Controller precisa do usbip-win2.
- **Descartados:** ViGEmBus (encerrado, só Xbox 360 e DS4), VIIPER (GPL-3, sem Steam Controller) e libvirtualhid
  (driver pago).
- **SDL:** o suporte direto à GameSir cobre só `10B8` (G7 Pro 8K) e `103C`, não a ZZZ. Ele também usa 16
  contagens/°/s, o valor que medimos.
- **Riscos:** há um relato aberto de tela azul no usbip-win2 (2026-11-29); falta provar que o HidHide esconde o
  controle original sem cortar a nossa leitura.

## O que difere do plano original

- A telemetria não vem do GameInput, e sim de `Windows.Gaming.Input.Custom` com a interface não
  documentada `IGipAggregation`. Ver [PROTOCOL.md](PROTOCOL.md).
- Existe um crate a mais, `engine`: o caminho pacote → saídas, comum ao serviço, ao diagnóstico e ao `replay`.

## Armadilhas

- **Modo errado:** `6700`/`6701` não têm giroscópio. Trocar o perfil onboard (M + Y/B/A/X) resolveu.
- **Nunca sugira SHARE+MENU** para isso: pode apagar os remapeamentos de teclado/mouse do perfil ativo.
- Abrir e fechar sessões em sequência pode travar o firmware. Mantenha a pausa de 5 s.
- O "SIM" para segundo plano no relatório `2026-12-15_0101_all` não vale; o teste foi corrigido depois.
- Os scripts `.ps1` precisam de BOM UTF-8 e de compatibilidade com o PowerShell 5.1.
- g7ctl e g7motion são GPL-3: use só os fatos, nunca o código.

## Testes com o controle

O agente pode iniciar `scripts\test-windows.ps1`, em segundo plano por causa da duração. Avise antes: os testes
são guiados, e a pessoa responde na janela "g7gyro - testes". Para checar só o código, use `-SkipHardware`.
Erros humanos (lado trocado, botão perdido) são normais: confira a captura antes de culpar o código.

## Repositórios consultados

Clone fora deste projeto, se precisar:
- https://github.com/link007113/G7Bridge (`5e8b3a1`)
- https://github.com/questionablesyntax/g7ctl (`1fec07e`)
- https://github.com/Rayekkk/G7InputBridge (`b729605`)
- https://github.com/VIGO-VI/g7motion (`eebb9a6`)
- https://github.com/broroeror/gamesir-linux-tools (`c0277a5`)
- https://github.com/KillerPixelCrew/sc2dsu (`6f1a738`)
