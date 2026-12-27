# Controle local

Use a raiz do Forge para todos os comandos. O controlador não cria processos persistentes. As etapas de implementação e a avaliação dos critérios de aceite continuam sob responsabilidade do agente ativo.

```sh
cargo xtask ronin status --json
cargo xtask ronin checkpoint M00 --next 'Gerar e validar as fixtures do herói'
# Exemplo quando a tarefa fixtures estiver implementada
cargo xtask ronin checkpoint M01 --next 'Importar e reabrir por hash' -- xtask fixtures
```

Cada checkpoint aceita apenas o marco atual. Execute-o depois de conferir a evidência específica do marco. A bateria mínima inclui formatação, check, clippy com avisos tratados como erro e testes do workspace com e sem recursos padrão. O trecho opcional após `--` acrescenta os argumentos de uma chamada Cargo local. Passe caminhos relativos. O comando precisa ser adequado ao workspace correspondente. Cada execução usa uma pasta nova em `.ronin/evidence/<marco>/`, com um relatório e saídas de cada comando limitadas a 64 KiB por fluxo. O hash BLAKE3 do conteúdo inclui lockfiles, código e receitas. Exclui timestamps, repositório Git, diretórios de saída, arquivos gerados de fixtures, progresso em Markdown e o cursor. O diretório da Engine só participa da assinatura dos checkpoints E.

O relatório guarda revisão Git, plataforma, hash dos insumos, comandos e hash do log. Erros interrompem o checkpoint, preservam o estado anterior e deixam os logs para diagnóstico. Para registrar pendências externas use `--blocked 'Unity sem instalação local'` antes de `--`. Repita a opção para cada ambiente. Uma lista fornecida substitui a anterior. As pendências não dispensam testes.

Um bloqueio de arquivo protege escrita e releitura. As revisões incrementais ficam em `.ronin/evidence/history/` e são publicadas antes da troca atômica de `.ronin/run.json`. Status lê a versão válida mais recente, mesmo se o cursor sumiu ou a publicação parou entre os dois arquivos. O primeiro checkpoint válido após a recuperação volta a publicar o cursor. Conserve o histórico e os relatórios vinculados. Eles protegem contra alterações acidentais, sem fornecer autenticação criptográfica de terceiros.

M13 permanece no cursor até a verificação explícita.

```sh
cargo xtask ronin verify-handoff --out .ronin/evidence/forge-handoff.json
cargo xtask ronin advance --from M13 --to E00 --json
```

A transferência exige 14 checkpoints com os testes CPU, uma nova compilação em diretório temporário, tarefas de geração, schemas, demos, validação e pacote, a documentação e os testes M12 nos dois perfis com árvore de runtime isolada. As tarefas e os testes de integração do Forge são responsáveis pela comparação por ID e pelo corpus positivo e negativo. A transferência fica bloqueada enquanto esses componentes faltarem. Uma segunda chamada a advance preserva qualquer progresso da Engine. Se houver alteração posterior no Forge, repita verify-handoff. A fase e o marco da Engine ficam preservados. A implementação da Engine começa pelo teste de consumo nativo, conforme [a rotina de execução](ronin-run.md).
