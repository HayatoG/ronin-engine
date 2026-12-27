# Combinar duas propostas de edição

`ronin reconcile` recebe dois lotes de arquivos do mesmo projeto na mesma revisão. Ele devolve uma proposta para `plan` e `apply`. O projeto e as sessões em execução continuam na revisão anterior. Não inclua `session_id` nos lotes.

## Exemplo no pátio

Execute na pasta `engine` com o binário `ronin` e o utilitário `jq` disponíveis. O exemplo usa uma cópia limpa, lê as revisões reais e preserva os três cenários de aceitação.

```bash
set -eu
work=$(mktemp -d)
root="$work/courtyard"
cp -R examples/courtyard "$root"
ronin --root "$root" forge inspect --asset chest_oak --json > "$work/base.json"

jq '.result | {
  schema_version:1, project_id, expected_revision:.revision, request_id:"art",
  operations:[{op:"forge.apply", asset_id:"chest_oak",
    expected_asset_revision:.asset_revision,
    operations:[{op:"recipe.set_material", material:"oak", color:[0.32,0.18,0.07,1]}]}]
}' "$work/base.json" > "$work/art.json"

jq '.result | {
  schema_version:1, project_id, expected_revision:.revision, request_id:"gameplay",
  operations:[{op:"component.set", scene:"courtyard", entity_id:"gate_frame",
    component:"Interaction", value:{range_m:1.75}}]
}' "$work/base.json" > "$work/gameplay.json"

ronin --root "$root" reconcile --left "$work/art.json" \
  --right "$work/gameplay.json" --request-id verified --json > "$work/report.json"
jq -e 'select(.ok) | .result.batch' "$work/report.json" > "$work/combined.json"
ronin --root "$root" plan --batch "$work/combined.json" --json > "$work/plan.json"
jq -e --slurpfile proof "$work/report.json" '
  .ok and (.result.proposed_revision == $proof[0].result.proposed_revision)
      and (.result.changed == $proof[0].result.changed)' "$work/plan.json"
ronin --root "$root" apply --batch "$work/combined.json" --json
```

Cada revisão de trabalho parte da mesma cópia protegida pelo journal. O editor valida cada lote separadamente, incluindo as revisões nativas do Forge. O reconciliador examina as entidades resolvidas antes e depois da alteração. Distingue propriedades como `Light.intensity` e `Light.color`. Remover um componente reserva todos os seus campos. A análise acompanha pais, referências de entidades, variantes de prefab, duplicações, associações antigas e novas de assets e a origem de cada `asset.fork`.

Uma edição no Forge reserva a receita inteira e seus produtos derivados. Alterar nós diferentes da mesma receita pode modificar a mesma geometria, animação ou forma de colisão. A análise recusa também uma mudança da largura da porta associada à instância cuja distância de interação está sendo editada. O diagnóstico identifica o asset, mostra os valores em `left` e `right` e identifica a instância em `via`. Operações desconhecidas falham na desserialização do lote ou na validação nativa.

Se os efeitos forem compatíveis, o editor aplica a sequência esquerda seguida da direita em uma terceira cópia. Executa em ordem de nome todos os cenários `tests/*.json` com suas sementes, seus inputs e suas asserções. A revisão original permanece em `result.revision`. Compare `result.proposed_revision` e `result.changed` com o plano antes de publicar. Se os testes do projeto mudarem entre os comandos, repita a reconciliação. A publicação verifica novamente a revisão do projeto.

| Resultado | Saída | Interpretação |
| --- | ---: | --- |
| `OK` | 0 | `result.batch` contém a proposta validada. `result.tests` resume a execução. |
| `E_REVISION_CONFLICT` | 5 | Uma das bases está vencida. Releia o projeto e os assets. |
| `E_RECONCILE_CONFLICT` | 5 | Consulte `result.conflicts` para resolver valores ou dependências concorrentes. |
| `E_RECONCILE_TEST` | 4 | Revise `result.tests[].first_failure` na execução combinada. |
| `E_RECONCILE_UNVERIFIED` | 4 | O projeto não declarou cenários de aceitação. |

A rotina aceita até 256 operações combinadas, 100 mil entidades e prefabs no grafo e 64 cenários. O relatório lista até 32 conflitos. As garantias cobrem referências declaradas e asserções executadas. Dependências implícitas no código de gameplay exigem cenários específicos.

## Reproduzir a prova

`cargo test --locked -p ronin-authoring reconcile::` usa cópias descartáveis. A função Rust `ronin_authoring::reconcile::verify(root)` aceita o diretório do pátio original. Ela exercita as duas propostas do exemplo e uma terceira que tenta mudar o vão da mesma porta para 0,82 m. Confirma o conflito, compara plano e aplicação em uma cópia privada e repete os cenários após a publicação nessa cópia.
