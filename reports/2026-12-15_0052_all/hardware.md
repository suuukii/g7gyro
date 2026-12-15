## Perguntas em aberto

Nenhuma respondida nesta rodada.

## Testes com o controle

| | Conexão | Teste | Resultado |
|---|---|---|---|
| ℹ️ | geral | Controle detectado | PIDs presentes: 6701 — o controle está num modo sem giroscópio. A causa provável é o perfil ativo usar teclas de teclado/mouse ou 1000 Hz |
| ✅ | geral | Troca de perfil | modo certo encontrado. 0.0 s: 6701 → 16.7 s:  → 17.9 s: 105E |
| ❌ | dongle | Sessão estável | the controller sends no motion data. factory: calls=1; by product id=false; ignored=0; controllers=1; last product=105E; last error=none; missing interfaces=[]; input: suspended=false; telemetry=0; pad=0; other=0 (last class/id/length None); dropped=0 |
| ✅ | dongle | Controle normal após a sessão | responde no XInput |
| ❌ | dongle | Testes interrompidos | interrompido pelo usuário. factory: calls=1; by product id=false; ignored=0; controllers=1; last product=105E; last error=none; missing interfaces=[] |
