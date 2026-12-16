<p align="center"><img src="assets/g7gyro.png" width="96" alt=""></p>

# g7gyro

[![CI](https://github.com/suuukii/g7gyro/actions/workflows/ci.yml/badge.svg)](https://github.com/suuukii/g7gyro/actions/workflows/ci.yml)

Usa o giroscópio e o acelerômetro do **GameSir G7 Pro – Edição Zenless Zone Zero** em jogos no Windows, sem o
GameSir Nexus aberto e sem alterar nada na memória do controle.

> **Primeira versão.** Testada no Windows 11 com o controle no dongle. O cabo e outras edições do G7 Pro não foram
> testados.

## Instalar

1. Baixe `g7gyro-…-setup.exe` em [Releases](https://github.com/suuukii/g7gyro/releases) e execute.
2. Para os modos Steam, Ports nativos e DualSense, marque **Instalar o driver do controle virtual**.
3. Abra o **g7gyro** pelo menu Iniciar, ligue o controle e escolha um modo.

O instalador não tem assinatura digital, então o Windows pode mostrar um aviso do SmartScreen. Confira o arquivo com o
`SHA256SUMS.txt` da mesma página. Para atualizar, execute o instalador novo. Para remover, use *Aplicativos
instalados* no Windows; suas configurações ficam em `C:\Program Files\g7gyro`.

## Modos

| Modo | O que os jogos veem | Precisa do driver |
|---|---|---|
| Steam | um Steam Controller, com giroscópio e os quatro botões traseiros | sim |
| Ports nativos | um DualShock 4 com giroscópio, para jogos que usam a SDL | sim |
| DualSense | um DualSense com giroscópio; os efeitos dos gatilhos viram vibração no LT e no RT | sim |
| Emuladores | movimento por DSU em `127.0.0.1:26760` (Cemu, Dolphin, Ryujinx) | não |

A vibração dos gatilhos pode ser desligada nos ajustes.

## Fechar é desligar

Fechar a janela deixa o g7gyro funcionando no ícone perto do relógio. Para desligar, use **Fechar e desligar o g7gyro**
no ícone ou na janela: o G7 volta a ser um controle de Xbox comum. Não encerre pelo Gerenciador de Tarefas, porque o
G7 pode continuar escondido; se acontecer, abra o g7gyro de novo.

## Problemas conhecidos

- **Controle em dobro na Steam:** acontece quando o g7gyro é aberto ou atualizado com a Steam já usando o G7. Desligue e
  ligue o controle.
- **Jogos com anti-cheat** podem não aceitar controles virtuais. O g7gyro desconecta o dele enquanto um jogo ou o
  cliente da Riot está aberto, mas não há garantia de nenhum fabricante. Use por sua conta.
- **GameSir Nexus:** o g7gyro pausa enquanto ele está aberto.

## Como funciona

Um serviço do Windows lê o controle e inicia quando ele conecta. A janela e o ícone rodam como usuário comum e só
pedem mudanças ao serviço. Ver [PROTOCOL.md](docs/PROTOCOL.md), [SECURITY.md](docs/SECURITY.md) e, para os testes com o
controle, [TESTING.md](docs/TESTING.md).

## Desenvolver no Windows

```powershell
git clone -b dev https://github.com/suuukii/g7gyro.git
cd g7gyro
powershell -ExecutionPolicy Bypass -File scripts\setup-windows.ps1   # confere e oferece instalar o que falta
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1   # instalador em dist\, com o Inno Setup 6
```

Para uma versão nova: mude `version` no `Cargo.toml`, atualize o `CHANGELOG.md` e envie uma tag `vX.Y.Z`. O GitHub gera o
instalador e deixa a versão como rascunho.

## Desenvolver no Mac

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings
cargo xwin build --release --target x86_64-pc-windows-msvc --workspace   # gera os .exe

cargo run -p replay -- --synthetic 30 --serve   # servidor DSU com movimento simulado
cargo run -p dsu-probe                          # em outro terminal
```

## Organização

| Crate | Papel |
|---|---|
| `g7-proto` | telemetria, sessão e formato de captura |
| `imu` | calibração e conversão de eixos |
| `mapper` | gyro → analógico/mouse |
| `dsu` | servidor e cliente DSU |
| `config` | arquivo TOML e validação |
| `control` | o que a janela pode pedir ao serviço |
| `engine` | junta os anteriores: um pacote entra, os estados das saídas saem |
| `virtual-pad` | Steam Controller e DualSense virtuais, pelo driver libvirtualgamepad |
| `win-device` | canal GIP do Windows; todo o `unsafe` fica em `ffi` |
| `g7gyro-svc` | o processo de segundo plano (serviço ou console) |
| `g7gyro-ui` | a janela e o ícone perto do relógio (`g7gyro.exe`) |
| `tools/*` | `dsu-probe`, `replay` e `g7gyro-diag` (testes guiados) |

Licença: MIT ou Apache-2.0, à sua escolha. Ver também [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
Projeto sem vínculo com GameSir, Microsoft, Valve ou HoYoverse.
