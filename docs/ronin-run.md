# Execução local Ronin

O roteiro canônico é [RONIN_FORGE_ENGINE.md](../RONIN_FORGE_ENGINE.md). [RONIN_ENGINE.md](../RONIN_ENGINE.md) preserva a versão separada. Forge na raiz (Parte I, M00–M13), transferência F1–F6 (Parte II, seção 1), depois Engine em `engine/` (Parte II, E00–E17), com workspace e lock próprios. A aprovação é técnica. Não há agendamento nem publicação.

Retome da raiz com `cargo xtask ronin status --json`. Confira `.ronin/run.json`, a última evidência em `.ronin/evidence/`, `git status`, [progresso](progress.md) e, na fase Engine, `engine/docs/progress.md`. Reexecute o último teste relevante e prossiga do primeiro critério sem prova. Refaça evidência vencida. Mantenha o progresso em disco a cada entrega.

Ao validar M13 execute `cargo xtask ronin verify-handoff --out .ronin/evidence/forge-handoff.json` e `cargo xtask ronin advance --from M13 --to E00 --json`. Confira o relatório e comece o teste de consumo do baú e da porta na mesma sessão. Em interrupção após essa mudança continue em E00. Registre pendências externas separadamente. Só marque conclusão com os testes da Parte II.
