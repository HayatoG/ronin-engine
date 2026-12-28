# Atualizar um jogo sem perder a revisão anterior

Mantenha o SDK antigo, o projeto de autoria, a instalação completa e uma cópia dos saves e replays. Trabalhe em outra pasta. A versão do jogo em `manifest.json`, a versão da Engine, o formato de cada documento e a revisão do conteúdo têm funções distintas. Aumentar `--game-version` muda a identificação da entrega. A compatibilidade de uma partida depende dos dados que a simulação precisa restaurar.

## Projeto, cenas e prefabs

Na cópia de um projeto confiável, use o novo SDK para conferir os contratos antes de editar. O comando `check` pode atualizar o script compilado e recuperar uma transação anterior.

```sh
ronin schema project --json
ronin schema scene --json
ronin schema prefab --json
ronin check --json
```

O projeto e o inventário de assets exigem `schema_version = 1`. O SDK de gameplay aceita `sdk_major = 1` ou [`sdk_major = 2`](../sdk/README.md) e a simulação usa 60 Hz. O campo `result.migrated` de `check` lista cenas e prefabs v0 convertidos em memória. A leitura preserva os arquivos originais. Para concluir a conversão em disco, edite os arquivos indicados na cópia de trabalho e use estas regras, inclusive nos filhos.

| Campo na versão 0 | Campo na versão 1 |
|---|---|
| `id` do documento | `scene_id` ou `prefab_id`, igual ao nome antes de `.scene.json` ou `.prefab.json` |
| `base` de um prefab | `extends` |
| `transform` | `components.Transform` |
| `rotation` em Transform | `rotation_xyzw`, preservando a ordem X, Y, Z, W |
| `parent` com ID do pai | `components.Parent.entity` com esse ID |
| `schema_version` | `1` após converter os campos |

Preserve os IDs das entidades. Se os dois nomes de um campo coexistirem, o carregador recusa a ambiguidade com `E_MIGRATION`. Resolva o valor a partir da versão de origem. Em caso de `E_VERSION`, abra o documento com o SDK que conhece o formato. Alterar somente o número pode descartar dados.

Repita `ronin check --json` e confirme que a lista de migrações ficou vazia. Confira as referências na cena com `ronin inspect --scene NOME --json`, substituindo NOME pelo ID da cena. Execute os cenários de sucesso e de falha do projeto. O conteúdo dos documentos participa da revisão, inclusive quando a conversão conserva a aparência da cena.

## Assets e scripts

- O inventário de autoria associa um ID lógico à fonte, ao hash da fonte, ao perfil e ao par de execução. O leitor v1 confere o GLB 2.0 e o manifesto de recurso juntos, incluindo versão, revisão e hashes. Preserve o perfil `game-static` ou `game-character` declarado. Cada arquivo do par admite até 256 MiB. Para `E_INTEGRITY`, restaure o conjunto da mesma revisão ou refaça a preparação a partir da fonte íntegra. Um manifesto avulso de outra versão pode referenciar índices diferentes.
- Preserve os IDs das peças e os nomes dos clipes usados por instâncias. Uma troca ao vivo pode falhar com `E_PART_IN_USE` ou `E_CLIP_IN_USE`. Ajuste as referências dependentes e obtenha novas revisões antes de refazer o [plano de autoria](authoring.md). O pacote instalado guarda o GLB preparado como fonte do inventário runtime. Conserve as receitas separadamente para futuras edições.
- Para atualizar o código TypeScript use `ronin compile --json` e valide novamente o projeto. Na troca de script em execução, `migrate(ctx)` só pode escrever estado via `ctx.state.set`. Guarde uma versão no próprio estado para evitar conversões duplicadas. A nova lógica passa por um tick privado de teste. Essa função não altera o formato de saves ou replays. Consulte a [API do SDK](../sdk/README.md).

## Saves e atualização da instalação

No macOS o slot padrão fica em `~/Library/Application Support/Ronin/<id>/save.json`. Feche o jogo e copie também `save.json.bak`, se existir. Instale a versão seguinte em uma pasta nova. Experimente a retomada usando uma cópia separada do slot. Se você colocou a cópia em `$HOME/Teste Ronin/save.json`, execute o comando abaixo na pasta do jogo atualizado.

```sh
./ronin-player --save "$HOME/Teste Ronin/save.json" --load
```

A leitura confere o selo e converte o save v0 em memória. O antigo `progress.player_position` vira `progress.position` e as âncoras ausentes são inicializadas. A próxima gravação usa v1. O slot tem limite de 16 MiB e bloqueio de escrita. A gravação usa arquivo temporário e conserva o último principal íntegro como `.bak`. Se o principal estiver ausente, truncado ou com checksum incorreto, a leitura procura a cópia válida. `E_SAVE_INTEGRITY` exige restaurar uma cópia íntegra. Uma versão futura ou um projeto incompatível interrompe a leitura mesmo com backup.

A retomada exige o mesmo ID de projeto, revisão de projeto, SDK principal, revisões de assets e revisão da cena. Em `E_SAVE_CONTENT`, volte à entrega correspondente e preserve o slot. O teste em macOS retomou o tick 130 nos dois jogos de exemplo após atualizar de 1.0.0 para 1.0.1 com `Content/` idêntico. Mudanças de gameplay exigem uma nova prova de compatibilidade. Consulte a [montagem do jogo](package.md).

Há uma migração específica para saves anteriores à mudança de licença dos exemplos. Todas as entradas do inventário precisam ter passado de `LicenseRef-Ronin-Local` para `MIT OR Apache-2.0`. O leitor recalcula a revisão com o rótulo anterior, exige correspondência exata e verifica a cena e o estado da simulação antes de atualizar as revisões em memória. A leitura preserva o arquivo original. A próxima gravação usa a revisão atual. Um inventário misto ou qualquer outra divergência de conteúdo impede a migração. Os replays continuam a exigir a revisão e a compilação originais para reprodução estrita.

## Replays

O formato v1 admite até 360.000 ticks e 128 MiB. A reprodução estrita compara o cabeçalho com o ambiente original, incluindo a identificação da simulação, plataforma, perfil, cena, seed, controles, scripts e assets. Uma gravação de desenvolvimento em TypeScript pode diferir da instalação com JavaScript compilado.

Para `E_REPLAY_INCOMPATIBLE`, recupere a combinação antiga e examine o campo indicado. Para `E_REPLAY_DIVERGENCE`, investigue o primeiro tick divergente. A busca repete as entradas desde a origem. Para comparar mudanças deliberadas entre versões, use `--compare` com `--other-root` e `--cross-revision` conforme o [guia de reprodução](replay.md). Preserve a gravação anterior e gere uma nova referência após validar a mudança.
