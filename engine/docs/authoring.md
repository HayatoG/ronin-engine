# Autoria transacional

Abra uma cópia de trabalho. Confira `ronin check --json` e `ronin forge inspect --asset narrow --json`. Na cena narrow_gate, a entidade gate_frame usa o asset narrow. A cena courtyard usa outra receita. Todos os comandos abaixo operam no diretório do projeto.

Use result.revision e result.asset_revision da inspeção no lugar de REV e ASSET. Salve como widen.json.

```json
{
  "schema_version": 1,
  "project_id": "courtyard",
  "request_id": "change-gate-1",
  "expected_revision": "REV",
  "operations": [
    {"op":"forge.set_parameter","asset_id":"narrow","expected_asset_revision":"ASSET","parameter":"clear_width_m","value":0.90},
    {"op":"asset.rebuild_and_bind","asset_id":"narrow","scope":"all_instances"}
  ]
}
```

```sh
ronin plan --batch widen.json --json
ronin apply --batch widen.json --json
ronin undo --request-id undo-1 --expected-revision REV_APLICADA
ronin redo --request-id redo-1 --expected-revision REV_DESFEITA
```

Confira o diff do plano antes de aplicar. Cada gravação usa um ID novo. Reenvie exatamente a mesma gravação para recuperar o recibo. Cada transação valida as dependências e as cenas na área privada, prepara o mundo e só o troca depois de persistir a revisão. O histórico conserva até 64 deltas. As ferramentas leem com o bloqueio e recuperam gravações interrompidas ao abrir o projeto. Evite leitores externos durante a publicação dos arquivos.

O [schema v1](../schemas/batch.v1.json) lista as operações e campos. Para modelar um novo recurso use forge.create com recipe. Para alterar apenas uma instância, crie uma cópia via asset.fork e associe o novo ID à entidade. Use forge.apply com as operações nativas informadas pela inspeção. O exemplo executável em `cargo xtask test-authoring` inclui o lote acima, uma falha intermediária, uma rejeição na preparação gráfica e a edição de uma entre duas instâncias.

## Licença de um recurso

Em `forge.create`, inclua o campo opcional `license` ao lado de `asset_id` se você tem autoridade para declarar os termos do recurso. Use uma expressão SPDX quando aplicável. Por exemplo, `"license": "CC0-1.0"` só se aplica a uma obra disponibilizada nesses termos. O campo aceita uma linha de até 512 bytes UTF-8. Sem o campo, a entrada recebe `LicenseRef-Ronin-Local` e nenhuma autorização para redistribuir é presumida.

Confira `result.license` em `ronin forge inspect --asset narrow --json`. A operação `asset.fork` preserva a licença de origem, assim como uma edição do recurso. O histórico registra a declaração junto com a criação. Para explorar outra declaração, use uma cópia de trabalho e revise os direitos das partes herdadas.
