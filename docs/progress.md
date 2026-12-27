# Ronin Forge

## M00 — 27/12/2026

- Estado — iniciado. A pasta estava vazia, sem Git, Cargo, xtask ou instruções locais.
- Ambiente — macOS arm64, Rust e Cargo 1.98.1 stable, Node 26.15.1, npm 11.21.3. Sem editor Unity encontrado em /Applications/Unity/Hub/Editor.
- Planos movidos da pasta Downloads, SHA-256 iguais antes e depois. Roteiro unificado d783b3562d5f50f67acdf0db1f0bd1b07801a588d0f731cc5fcaabae255365dc e roteiro da Engine 1c72c1e58e71d0b3abc40e542b0f08bd75545de43cf8d2d5db0b17a3d2d264dc.
- Decisão — Git local, Forge na raiz, consumidor e futura Engine independentes. Ver [continuidade](ronin-run.md). Sem publicação.
- Próxima ação — validar o controlador, o experimento GLB e o build CPU.

## M00 · Resultado comprovado

A verificação CPU passou nas duas configurações e em cópia limpa offline. Os testes confirmaram perda de metadados na conversão tipada, recuperação do cursor, exclusão de gravações concorrentes e rejeição de transferência incompleta ou vencida. Ver ADRs 0001–0003 e .ronin/evidence/M00/dependencies.json. Unity permanece pendente.

[Comandos e relatório](../.ronin/evidence/M00/run-9LvyjM/summary.json). Próxima ação — Gerar e validar o herói animado e implementar inspect.
