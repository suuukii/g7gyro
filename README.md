# g7gyro

Giroscópio e acelerômetro reais do **GameSir G7 Pro – Edição Zenless Zone Zero** no Windows, sem o
GameSir Nexus aberto e sem alterar nada no controle.

> **Estado: em construção.** A leitura do controle e a saída DSU estão escritas e testadas com dados
> simulados, mas **ainda não foram testadas com o controle real**.

| Parte | Estado |
|---|---|
| Leitura do IMU (cabo e dongle) | escrita, falta testar no controle |
| Calibração e mapeamento gyro → analógico/mouse | lógica pronta; as saídas virtuais vêm na fase 4 |
| Servidor DSU (Ryujinx, Cemu, Dolphin, Eden) | pronto, falta testar nos emuladores |
| Controle virtual, Steam, serviço do Windows, interface | não iniciados |

## Testar no Windows

```powershell
powershell -ExecutionPolicy Bypass -File scripts\test-windows.ps1
```

O script compila, guia os testes com o controle e grava o relatório em `%USERPROFILE%\g7gyro-reports`.
Detalhes em [docs/TESTING.md](docs/TESTING.md).

Para usar direto com um emulador (DSU em `127.0.0.1:26760`):

```powershell
.\target\release\g7gyro-svc.exe --console --dump
```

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
| `engine` | junta os anteriores: um pacote entra, os estados das saídas saem |
| `win-device` | canal GIP do Windows; todo o `unsafe` fica em `ffi` |
| `g7gyro-svc` | o processo de segundo plano (por enquanto, só no console) |
| `tools/*` | `dsu-probe`, `replay` e `g7gyro-diag` (testes guiados) |

Licença: MIT ou Apache-2.0, à sua escolha. Ver também [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
Projeto sem vínculo com GameSir, Microsoft, Valve ou HoYoverse.
