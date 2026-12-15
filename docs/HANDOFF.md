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
| **Leitura em segundo plano** | ❌ sem janela em foco, chegam zero amostras. **Bloqueia o uso em jogos** |
| Memória e CPU do serviço | ❌ 14,6 MB e 0,78% (metas: 8 MB e 0,5%), medidos sem telemetria |
| Cabo (`105D`), inclinação do sensor (8,1°) | não testados |
| Controle virtual, Steam, HidHide, interface, instalador | não iniciados |

## Próximo passo: ler em segundo plano

Hipótese: o `Windows.Gaming.Input` só entrega entrada ao dono da janela em foco, exceto para `LocalSystem`.
G7Bridge e G7 InputBridge rodam assim. Foi proposto ao dono do projeto um serviço mínimo em `LocalSystem`,
início manual, com comandos para instalar e remover.

**O dono do projeto ainda não respondeu. Pergunte antes de criar, instalar ou pedir administrador.**

Se for aprovado:
1. Fazer o mínimo no `g7gyro-svc` e medir a telemetria com outra janela em foco. Só depois otimizar.
2. Referências no G7 InputBridge (MIT): `ControllerService.cs` e `ServiceSetup.cs`.
3. O executável do serviço deve ficar numa pasta que usuários comuns não possam alterar, não em `target\`.
4. Registrar o motivo do `LocalSystem` em [SECURITY.md](SECURITY.md).

Depois: testar num emulador, repetir no cabo, fazer o giro de 360° na mesa e reduzir memória e CPU.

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
