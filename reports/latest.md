# Relatório g7gyro

- **Resultado:** ❌ há falhas
- **Commit:** 1ad5f0c feat(diag): recognise HID game modes and record profile switches
- **Fase:** all
- **Data:** 2026-12-15 00:55

## Perguntas em aberto

- **2.3 O Nexus consegue usar o controle quando o g7gyro sai da frente?** (dongle): processo detectado: true; reconheceu o controle: true

## Testes com o controle

| | Conexão | Teste | Resultado |
|---|---|---|---|
| ✅ | geral | Controle detectado | PIDs presentes: 105E |
| ❌ | dongle | Sessão estável | the controller sends no motion data. factory: calls=1; by product id=false; ignored=0; controllers=1; last product=105E; last error=none; missing interfaces=[]; input: suspended=false; telemetry=0; pad=0; other=0 (last class/id/length None); dropped=0 |
| ✅ | dongle | Controle normal após a sessão | responde no XInput |
| ✅ | dongle | Convivência com o Nexus | processo detectado: true; reconheceu o controle: true |

## Serviço em segundo plano

- ❌ Memória (só DSU): 14,71 MB (meta < 8 MB)
- ❌ CPU (de um núcleo): 0,85 % (meta < 0,5 %)
- ✅ Latência interna média: 0,00 ms (meta < 2 ms)
- ❌ Cliente DSU recebeu amostras do serviço
- ❌ Telemetria: 0,0 Hz, 0 amostras

## Compilação e testes

- ✅ Compilação (0.4 s)
- ✅ Testes automáticos (1.1 s)
- ✅ Clippy (0.4 s)
- ✅ Formatação (0.3 s)

## Ambiente

- **windows**: 26H2 (build 26300.10248)
- **architecture**: AMD64
- **rustc**: rustc 1.100.1 (20ddd0171 2026-11-25)
- **gameinput**: 0.2309.26100.10248
- **nexus_running**: False
- **software**: Microsoft GameInput 4.0.306.0
- **device_interfaces**: {020bc73c-0dca-4ee3-96d5-ab006ada5938} 105D; {020bc73c-0dca-4ee3-96d5-ab006ada5938} 105E; {378de44c-56ef-11d1-bc8c-00a0c91405dd} 0575&MI_01&Col03; {378de44c-56ef-11d1-bc8c-00a0c91405dd} 105F&MI_01&Col03; {378de44c-56ef-11d1-bc8c-00a0c91405dd} 6700&MI_01&Col03; {378de44c-56ef-11d1-bc8c-00a0c91405dd} 6701&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&IG_00; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&MI_01&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&MI_01&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 0575&MI_01&Col04; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&IG_00; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&MI_01&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&MI_01&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 105F&MI_01&Col04; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_00&IG_00; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_01&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_01&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 6700&MI_01&Col04; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_00&IG_00; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_01&Col01; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_01&Col02; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_01&Col03; {4d1e55b2-f16f-11cf-88cb-001111000030} 6701&MI_01&Col04; {884b96c3-56ef-11d1-bc8c-00a0c91405dd} 0575&MI_01&Col01; {884b96c3-56ef-11d1-bc8c-00a0c91405dd} 105F&MI_01&Col01; {884b96c3-56ef-11d1-bc8c-00a0c91405dd} 6700&MI_01&Col01; {884b96c3-56ef-11d1-bc8c-00a0c91405dd} 6701&MI_01&Col01; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 0575; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 105D; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 105E; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 105F; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 6700; {a5dcbf10-6530-11d2-901f-00c04fb951ed} 6701; {ec87f1e3-c13b-4100-b5f7-8b84d54260cb} 0575&MI_00; {ec87f1e3-c13b-4100-b5f7-8b84d54260cb} 105F&MI_00; {ec87f1e3-c13b-4100-b5f7-8b84d54260cb} 6700&MI_00&IG_00; {ec87f1e3-c13b-4100-b5f7-8b84d54260cb} 6701&MI_00&IG_00; {f3b4c28a-53e3-48dc-9c2b-f99db893cdff} 0575&IG_00; {f3b4c28a-53e3-48dc-9c2b-f99db893cdff} 105F&IG_00; {f3b4c28a-53e3-48dc-9c2b-f99db893cdff} 6700&MI_00&IG_00; {f3b4c28a-53e3-48dc-9c2b-f99db893cdff} 6701&MI_00&IG_00
