# Relatório g7gyro

- **Resultado:** ❌ há falhas
- **Commit:** 33a14e1 feat(diag): run guided tests in a focused window and measure background input
- **Fase:** all
- **Data:** 2026-12-15 01:05

## Perguntas em aberto

- **2.2 Eixos e sinais do gyro/acelerômetro** (dongle): DIVERGEM do padrão. pitch: +X / [-0.01, -0.09, -1.14] g; roll: -Z / [-0.47, 0.89, -0.09] g; yaw: -Y / [-0.04, 1.00, -0.08] g; 
- **2.4 Os botões continuam chegando ao Windows durante a sessão?** (dongle): SIM: durante a sessão, 15/15 botões no XInput e 5/15 na mensagem GIP normal
- **2.3 A telemetria traz os valores do perfil onboard ou os brutos?** (dongle): nenhuma diferença entre os dois grupos: ou o perfil ativo não tem remapeamento, ou eles são iguais. Para confirmar, remapeie um botão no Nexus e repita
- **O movimento continua com outra janela em primeiro plano?** (dongle): SIM: 175 amostras em 4 s em segundo plano, 250 em 4 s de volta ao foco; 2 suspensões avisadas pelo Windows
- **2.3 O Nexus consegue usar o controle quando o g7gyro sai da frente?** (dongle): processo detectado: true; reconheceu o controle: true

## Testes com o controle

| | Conexão | Teste | Resultado |
|---|---|---|---|
| ✅ | geral | Controle detectado | PIDs presentes: 105E |
| ✅ | dongle | Telemetria 0x10 recebida | sim; bateria 98%, carregando: false |
| ✅ | dongle | Repouso | bias [0.4, -0.4, -0.2] contagens, ruído [1.8, 2.0, 1.7], aceleração média [116, 8155, -65] (\|a\| = 8157; 8192 = 1 g) |
| ✅ | dongle | Eixo pitch | gyro [31, 0, -2]° (esperado +X, veio +X); acelerômetro [-0.01, -0.09, -1.14] g (esperado -Z) |
| ❌ | dongle | Eixo roll | gyro [-3, 2, -30]° (esperado +Z, veio -Z); acelerômetro [-0.47, 0.89, -0.09] g (esperado +X) |
| ❌ | dongle | Eixo yaw | gyro [-7, -30, 4]° (esperado +Y, veio -Y); acelerômetro [-0.04, 1.00, -0.08] g |
| ❌ | dongle | Escala (360°) | faltaram giros válidos |
| ❌ | dongle | Botões na telemetria | não detectados: LB |
| ℹ️ | dongle | Botões no Windows (2.4) | durante a sessão, 15/15 botões no XInput e 5/15 na mensagem GIP normal |
| ℹ️ | dongle | Perfil onboard (2.3) | nenhuma diferença entre os dois grupos: ou o perfil ativo não tem remapeamento, ou eles são iguais. Para confirmar, remapeie um botão no Nexus e repita |
| ✅ | dongle | Servidor DSU | 313 amostras em 5 s; latência até o cliente: mediana 0.10 ms, p99 0.17 ms (meta < 2 ms) |
| ✅ | dongle | Taxa do IMU | 62.5 Hz, jitter 1.0 ms, maior intervalo 20 ms, ~0 perdidas de 10952, 0 descartadas pela fila |
| ℹ️ | dongle | Canal GIP | factory: calls=1; by product id=false; ignored=0; controllers=1; last product=105E; last error=none; missing interfaces=[]; input: suspended=false (1 suspends, 2 resumes); telemetry=10952; pad=1404; other=0 (last class/id/length None); dropped=0 |
| ℹ️ | dongle | Memória do diagnóstico | 19.8 MB (o serviço é medido à parte) |
| ℹ️ | dongle | Movimento em segundo plano | SIM: 175 amostras em 4 s em segundo plano, 250 em 4 s de volta ao foco; 2 suspensões avisadas pelo Windows |
| ✅ | dongle | Controle normal após a sessão | responde no XInput |
| ✅ | dongle | Convivência com o Nexus | processo detectado: true; reconheceu o controle: true |

## Serviço em segundo plano

- ❌ Memória (só DSU): 14,64 MB (meta < 8 MB)
- ❌ CPU (de um núcleo): 0,78 % (meta < 0,5 %)
- ✅ Latência interna média: 0,00 ms (meta < 2 ms)
- ❌ Cliente DSU recebeu amostras do serviço
- ❌ Telemetria: 0,0 Hz, 0 amostras

## Compilação e testes

- ✅ Compilação (20 s)
- ✅ Testes automáticos (12 s)
- ✅ Clippy (7.7 s)
- ✅ Formatação (0.3 s)

## Ambiente

- **windows**: 26H2 (build 26300.10248)
- **architecture**: AMD64
- **rustc**: rustc 1.100.1 (20ddd0171 2026-11-25)
- **gameinput**: 0.2309.26100.10248
- **nexus_running**: False
- **developer_mode**: False
- **elevated**: False
- **software**: Microsoft GameInput 4.0.306.0
- **device_interfaces**: {020bc73c-0dca-4ee3-96d5-ab006ada5938} 105D; {020bc73c-0dca-4ee3-96d5-ab006ada5938} 105E; {378de44c-56ef-11d1-bc8c-00a0c91405dd} 0575&MI_01&Col03; {378de44c-56ef-11d1-bc8c-00a0c91405dd} 105F&MI_01&Col03; {378de44c-56ef-11d1-bc8c-00a0c91405dd} 6700&MI_01&Col03; {378de44c-56ef-11d1-bc8c-00a0c91405dd} 6701&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&IG_00; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&MI_01&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&MI_01&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&MI_01&Col04; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&IG_00; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&MI_01&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&MI_01&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&MI_01&Col04; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_00&IG_00; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_01&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_01&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_01&Col04; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_00&IG_00; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_01&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_01&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_01&Col04; {884b96c3-56ef-11d1-bc8c-00a0c91405dd} 0575&MI_01&Col01; {884b96c3-56ef-11d1-bc8c-00a0c91405dd} 105F&MI_01&Col01; {884b96c3-56ef-11d1-bc8c-00a0c91405dd} 6700&MI_01&Col01; {884b96c3-56ef-11d1-bc8c-00a0c91405dd} 6701&MI_01&Col01; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 0575; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 105D; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 105E; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 105F; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 6700; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 6701; {ec87f1e3-c13b-4100-b5f7-8b84d54260cb} 0575&MI_00; {ec87f1e3-c13b-4100-b5f7-8b84d54260cb} 105F&MI_00; {ec87f1e3-c13b-4100-b5f7-8b84d54260cb} 6700&MI_00&IG_00; {ec87f1e3-c13b-4100-b5f7-8b84d54260cb} 6701&MI_00&IG_00; {f3b4c28a-53e3-48dc-9c2b-f99db893cdff} 0575&IG_00; {f3b4c28a-53e3-48dc-9c2b-f99db893cdff} 105F&IG_00; {f3b4c28a-53e3-48dc-9c2b-f99db893cdff} 6700&MI_00&IG_00; {f3b4c28a-53e3-48dc-9c2b-f99db893cdff} 6701&MI_00&IG_00
