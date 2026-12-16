# Protocolo

O que se sabe do protocolo e de onde veio cada informação. No controle do projeto, só o
dongle foi testado até agora (relatórios em `reports/`); a coluna "Evidência" diz em que controle foi observado.

## Identidades USB (VID `3537`)

| PID | O que é | Evidência | g7gyro |
|---|---|---|---|
| `105D` | ZZZ no cabo | dono de uma ZZZ, firmware 6.31 (gamesir-linux-tools #56) | suportado |
| `105E` | ZZZ no dongle | o mesmo dono, dongle 6.11; controle do projeto, rev. 6.15 (`2026-12-15_0053_all`) | suportado |
| `100A` | perfil ativo com tecla de teclado/mouse **ou** 1000 Hz | g7ctl, em outra edição | explica como sair |
| `105F` | provável equivalente ao `100A` na ZZZ | visto no PC do projeto; interfaces XUSB + HID | explica como sair |
| `6700`, `6701` | modo de jogo HID, sem canal de movimento | `6701` no controle do projeto (rev. 6.15); cabo = `6700`, dongle = `6701`, firmware 2.55 de outra edição (gamesir-linux-tools #88) | explica como sair |
| `1022` | nativo, sem protocolo vendor | g7ctl | explica como sair |

- **PID desconhecido da GameSir** (por exemplo, depois de uma atualização de firmware): o g7gyro abre a
  sessão e só aceita o controle se, em 3 s, chegar telemetria no formato abaixo com cerca de 1 g no
  acelerômetro. Os PIDs conhecidos têm prioridade, e os modos sem giroscópio continuam recusados. Coberto só
  por testes de unidade: nunca vimos um PID novo de verdade.
- `100A` não é um "modo": aparece quando o perfil onboard ativo usa teclado/mouse ou 1000 Hz. Trocar de
  perfil basta. O handshake `"gamesirapp"` também tira o controle desse estado, mas o reenumera no USB.
  O g7gyro não o envia; `105D`/`105E` não precisam dele, segundo as observações em `109B` e `1004`.
- O PC do projeto já registrou `105D` e `105E` com a interface do driver GIP
  (`020BC73C-0DCA-4EE3-96D5-AB006ADA5938`), então a ZZZ também expõe o modo certo no Windows.
- `6700`/`6701`: na outra edição, um perfil ativo com tecla de teclado leva o dongle para `6701`, e lá
  nem o heartbeat nem o `"gamesirapp"` tiveram resposta. Com o firmware 2.55, o controle também saía de
  `109B` sozinho ao ser iniciado pelo driver do Linux. Na ZZZ do projeto, trocar o
  perfil onboard bastou: `6701` → `105E` em cerca de 1 s, e ficou estável (`2026-12-15_0052_all`).
- ⚠️ **SHARE + MENU não é uma simples troca de modo.** Segundo o g7ctl, apaga os remapeamentos de
  teclado/mouse do perfil ativo e da camada Shift. O g7gyro nunca pede isso sem avisar.

## Saber se o controle está ligado

O dongle (`105E`) fica presente mesmo com o controle desligado ou na dock. O driver Xbox do Windows cria um filho dele,
`USB\VID_045E&PID_02FF&IG_00`, só enquanto há um controle conectado. Medido em 2026-12-15 pelo histórico do Windows: o
filho chegou às 20:24:58 e saiu às 20:34:56, e os quatro lugares do XInput ficaram vazios depois disso. O filho
`HID\VID_045E&PID_02FF&IG_00` traz a interface XUSB (`EC87F1E3-C13B-4100-B5F7-8B84D54260CB`), que o Windows usa como
gatilho para iniciar o serviço. Esses números são os mesmos para qualquer controle de Xbox; por isso o g7gyro confere se
o pai é da GameSir (`3537`).

## Esconder o controle de Xbox

Medido em 2026-12-15, no dongle: a telemetria vem do dongle, e não do filho `045E:02FF`. Com a regra
`D:P(A;;GA;;;SY)` no filho, XInput, HID e Steam deixam de abri-lo e a telemetria continua a 62,5 Hz.

- A regra gravada (`CM_DRP_SECURITY_SDS`) vale quando o controle conecta. `SetKernelObjectSecurity` muda o que já está
  conectado, na hora; quem já o tinha aberto continua com ele.
- Não há um bom jeito de tirá-lo de quem já o abriu. Reiniciar a porta USB (`IOCTL_USB_HUB_CYCLE_PORT`) desliga o
  controle. Pedir a remoção (`CM_Disable_DevNode`) faz a Steam largá-lo, mas o `GameInputRedistService` recusa e o XInput
  deixa de ver o G7 até ele reconectar.
- Apagar a regra com `CM_Set_DevNode_PropertyW` e `DEVPROP_TYPE_EMPTY` falha com `0x1F`; use
  `CM_Set_DevNode_Registry_PropertyW` sem valor.
- `Windows.Gaming.Input` ainda lista o G7, pelo dongle. GameInput não foi testado.
- Desativar o filho não serve: `XboxService` e `GameInputRedistService` o mantêm aberto e o Windows recusa (`0x17`).

## Como o canal é aberto no Windows

O G7 InputBridge atual **não usa o GameInput** para a telemetria; usa
`Windows.Gaming.Input.Custom`, que já vem no Windows. O g7gyro faz o mesmo:

1. Registra uma fábrica para a interface GIP `082E402C-07DF-45E1-A5AB-A3127AF197B5` (IGamepad). Se o
   Windows não a chamar em 3 s, tenta também o registro por VID/PID (reserva nossa, não testada).
2. O Windows chama `CreateGameController` e espera um objeto com a interface **não documentada**
   `IGipAggregation` (`06E58977-7684-4DC5-BAD1-CDA52A4AA06D`), que recebe o controle "externo" em
   `SetOuter`.
3. Depois disso, entrega as mensagens GIP em `IGipGameControllerInputSink::OnMessageReceived` e aceita
   comandos em `GipGameControllerProvider::SendMessage`.

O driver Xbox e a autenticação continuam com o Windows. O risco é o passo 2 mudar numa atualização.

## Sessão (tudo o que o g7gyro envia)

| Mensagem | Classe / id | Dados | Quando |
|---|---|---|---|
| Início | Command / `0F` | `F2` | ao abrir; de novo se a telemetria parar por 1 s (esperas de 1, 2, 4, 8, 8 s) |
| Heartbeat | Command / `0F` | `F2 00` | a cada 250 ms (o Nexus usa ~316 ms) |

Sem heartbeat, o controle encerra a sessão sozinho. O tipo `SessionMessage` só tem esses dois valores,
então comandos de configuração (`03`, `04`...) não podem ser enviados nem por engano.

Abrir e fechar sessões em sequência pode travar o firmware (g7ctl). Por isso há uma pausa de 5 s antes
de reabrir depois de uma falha.

## Vibração

Comando padrão do Xbox: Command / `09`, com `00 0F LT RT grave agudo FF 00 00` (forças de 0 a 100). Dura no máximo 2,55 s
e é repetido a cada 1 s, para o controle parar sozinho se o programa morrer. Medido no dongle em 2026-12-15: o tremor no
acelerômetro subiu de cerca de 0,002 g para 0,10 a 0,39 g em seis de seis tentativas. O cabo não foi
testado.

Os motores dos gatilhos funcionam: medidos pelo DualSense virtual, com LT apertado a variação subiu de 0,003 g para
0,053 g. O G7 não endurece o gatilho, então os efeitos do DualSense viram vibração (`g7gyro-svc/src/triggers.rs`); uma
arma para de tremer depois do ponto de disparo.

## Telemetria (id `10`)

Chega como Command / `10`, com 60 bytes; a posição abaixo é a do pacote USB, que tem 4 bytes a mais no
início. O primeiro byte de dados (4) é `E0`; outros valores são respostas a consultas.

| Posição | Conteúdo |
|---|---|
| 5–8 | LX, LY, RX, RY **processados** (centro `80`, 0 = esquerda/cima) |
| 9–11 | botões **processados** (depois dos remapeamentos onboard) |
| 12–13 | LT, RT processados |
| 17–22 | gyro X, Y, Z (`i16` LE) |
| 23–28 | acelerômetro X, Y, Z (`i16` LE) |
| 32, 33 | carregando (bit 0), bateria em % |
| 51–54 | analógicos brutos |
| 55–58 | botões brutos; 57 e 58 incluem L4, R4, L5 e R5 |
| 59–60 | gatilhos brutos |

Botões: byte 9/55 = direcional no nibble baixo (0 = cima, sentido horário, `F` = solto), X `10`, A `20`,
B `40`, Y `80`. Byte 10/56 = LB, RB, LT, RT, View, Menu, L3, R3, do bit 0 ao 7. Byte 11/57 = Xbox `01`,
Share `02`, L4 `08`, R4 `10`. Byte 58 = L5 `01`, R5 `02`.

As saídas usam os valores processados, para respeitar o perfil do Nexus. A ativação do gyro usa o botão
físico.

## Escala e eixos

| Item | Valor padrão | Origem |
|---|---|---|
| Gyro | 16 contagens/°/s | medido na ZZZ do projeto (abaixo); o g7motion também diz 16. O InputBridge mediu 14,29 em outra edição |
| Inclinação do gyro | 8,1° em torno de X | InputBridge; **não confirmada** na ZZZ |
| Acelerômetro | 8192 contagens/g | medido na ZZZ: 8157 em repouso |
| Eixos | X arfagem, Y guinada, Z rolagem, como no DS4 | medido na ZZZ, sem trocas nem inversões |

A escala saiu da captura `2026-12-15_0101_all`, comparando a gravidade entre poses paradas com a rotação
que o gyro acumulou no caminho. Isso não depende da direção do movimento. Com 14,29, o erro típico foi de
3 a 4°; com 16, de 1,2 a 1,7° (o melhor ajuste ficou entre 16 e 16,6). Os dados não bastam para a
inclinação: entre -2° e 10° o erro quase não muda. Falta o giro de 360° apoiado na mesa.

Dentro do g7gyro, tudo segue a convenção do SDL: X para a direita, Y para cima, Z para o jogador,
rotações pela regra da mão direita. Em repouso na mesa, Y = +1 g. Na saída DSU: aceleração
`(-x, -y, -z)` e gyro `(x, -y, -z)`. Os sinais foram derivados do cliente do Dolphin e conferem com o
mapeamento do sc2dsu para o Eden/Yuzu.

## O que os relatórios responderam (dongle, `2026-12-15_0101_all`)

- **Os botões continuam no XInput durante a sessão:** 15 de 15 testados (LB não foi apertado a tempo).
  Share e L4/R4/L5/R5 só existem na telemetria.
- **A telemetria traz os dois grupos,** processado e bruto. Sem remapeamento, L4/R4/L5/R5 aparecem só no
  bruto. Falta ver um botão remapeado no Nexus mudar o grupo processado.
- **Taxa:** 62,5 Hz, jitter de 1,0 ms, nenhuma perda em 10.952 amostras.
- **Saída:** o controle volta ao XInput sem reconectar, e o Nexus o reconhece depois.
- **Entrada em segundo plano.** Num console comum, o Windows chamou a factory com a `105E` e aceitou os
  envios, mas não entregou nenhuma mensagem, nem a de botões (`2026-12-15_0053_all`). Causa provável: o
  `Windows.Gaming.Input` só entrega entrada ao processo dono da janela em foco, e a do console é do
  terminal. O G7Bridge documenta duas exceções: `LocalSystem`, ou administrador com Modo Desenvolvedor.
  Com uma janela própria em foco, tudo chegou; minutos depois, o serviço sem janela recebeu zero de novo.
  Ao perder o foco, o Windows avisou a suspensão e o fluxo parou (cortes de 2,4 s e 1,8 s). O "SIM" desse
  relatório não vale: o teste não conferia se a janela já tinha voltado ao foco.

- **Como `LocalSystem`, a entrada chega sem foco** (2026-12-15, commit `4e6654c`, dongle, sem Modo
  Desenvolvedor). O `g7gyro-svc --console` sem mudanças, numa tarefa agendada temporária e sem janela,
  recebeu 1.871 amostras em 30 s com o controle parado (62,5 Hz, nenhuma perda) e 1.865 com ele em movimento
  (62,4 Hz, 1 perda). Giro e aceleração variaram nos três eixos. Outro processo, como usuário comum, viu no
  XInput A, B, X, Y, LB, RB, R3, View, Menu e o direcional. Não foi testado com um jogo aberto.

## Em aberto

- Cabo (`105D`) e inclinação do gyro.
- Como `LocalSystem`: convivência com um jogo em foco.
