# Jobs locais de simulação

Um job v1 seleciona um cenário já compilado e fixa as entradas utilizadas pelo processo filho. O único perfil executável desta versão usa `sandbox-exec` no macOS. A execução ocorre na própria máquina, sem integração com Cairina Compute, conexão de rede ou serviço permanente.

## Criar e executar

A partir de `engine/`, use o mesmo binário `ronin` para as duas chamadas. O caminho depois de `--root` identifica o projeto. Os caminhos de `--job` e `--out` são relativos à pasta onde o comando roda ou podem ser absolutos.

```bash
set -eu
work=$(mktemp -d)
ronin schema job --json
ronin --root examples/courtyard job create \
  --scenario complete_run --seed 91071 --timeout-ms 15000 \
  --out "$work/job.json" --json
ronin --root examples/courtyard job run \
  --job "$work/job.json" --out "$work/result" --json
cat "$work/result/receipt.json"
```

Forneça um arquivo novo para `job create` e um diretório novo para cada `job run`. O processo recusa um destino existente. Para repetir a simulação, mantenha o mesmo documento e mude o diretório de resultados. Se omitir `--seed`, o job usa a seed do cenário. A alteração de seed só afeta a cópia privada.

## Conteúdo de job.json

| Campo | Significado |
| --- | --- |
| `schema_version`, `action` | Versão 1 e ação única `scenario.run`. O contrato recusa campos desconhecidos e comandos livres. |
| `scenario`, `scene`, `seed` | ID em `tests/`, cena inicial declarada no cenário e seed inteira sem sinal de 64 bits. |
| `platform` | Sistema, arquitetura, versão da Engine e backend de isolamento. |
| `hashes` | BLAKE3 do executável, da seleção de documentos do projeto, do arquivo original de cenário, da sequência de ações expandida, dos assets de runtime e do script compilado. |
| `resources` | Um worker, até 1.800 ticks conforme o cenário, cópia de até 256 MiB e 4.096 arquivos, stdout de até 65.536 bytes, rede e GPU desativadas. Esses limites não definem um teto de memória residente do processo. |
| `timeout_ms` | De 1 a 120.000 ms. O relógio começa no lançamento do filho, após copiar e conferir os dados. |
| `expected_artifacts` | Nomes fixos `job.json`, `report.json` e `receipt.json`. |
| `job_id` | Digest canônico do documento calculado com `job_id` vazio. Possibilita detectar alterações acidentais. Não há assinatura de origem. |

O processo pai cria uma cópia privada a partir de `ronin.toml`, do cenário solicitado, de `scripts/game.json`, dos módulos em `src`, das cenas, prefabs, mapas de ações e dos pares de runtime declarados em `assets/manifest.json`. Receitas privadas de autoria, outras pastas de testes e histórico do editor ficam fora da cópia. Links simbólicos e arquivos com vários links físicos são recusados. A verificação recompõe o documento a partir da própria cópia antes de lançar o filho. Uma troca de executável ou de plataforma causa `E_INCOMPATIBLE`. Mudanças nos dados, na seed ou nos limites após a criação causam `E_INTEGRITY`. Gere outro job para uma nova revisão.

O filho recebe um ambiente limpo, verifica que a leitura de um arquivo irmão e a escrita de um arquivo interno foram bloqueadas e só então abre o cenário. Consulte [a decisão sobre scripts](adr/0005-scripting.md). Se o backend faltar, a operação retorna `E_SANDBOX_UNAVAILABLE`. A consulta de schema continua disponível.

## Resultado e cancelamento

Apenas o pai grava os artefatos. O primeiro arquivo é o job validado. O segundo contém as asserções e o estado final ou o diagnóstico da interrupção. O recibo é publicado por último, com o PID quando houve lançamento, a seed, o tempo, os limites e os hashes dos dois arquivos anteriores. Uma interrupção do próprio pai pode deixar o diretório incompleto. Considere concluídas apenas as pastas com recibo íntegro.

Um cenário reprovado mantém o relatório de falha. O limite de tempo produz `E_TIMEOUT`. Para cancelar uma execução pela API Rust, passe um `AtomicBool` exclusivo desse job a `ronin_agent::jobs::run` e altere seu valor para `true` com `Ordering::Release` em outra thread. O pai encerra e recolhe o filho correspondente e devolve `E_CANCELLED`. Uma validação recusada antes da criação da pasta de saída não produz recibo.

## Prova R18

No macOS, `cargo xtask test-jobs` usa uma cópia de confiança do pátio. A prova compara as asserções, a sequência de ações, a revisão e o estado final do processo principal com os do worker. Executa também dois processos em paralelo, cancela um após o lançamento e provoca um timeout e uma falha de asserção em cópias separadas. Ao final, relê os hashes das evidências anteriores e testa a recusa de sobrescrita.

O resultado identifica a pasta em `out` e os 16 arquivos em `artifacts`. Eles incluem a referência e três documentos por execução em `success/`, `parallel/`, `cancelled/`, `timeout/` e `failed/`. A pasta de prova é preservada em `target/job-smoke/` por padrão.
