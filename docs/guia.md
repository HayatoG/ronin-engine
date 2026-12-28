# Ronin Forge 1.0.0 em português

Com o Forge, você pode construir modelos a partir de receitas JSON, editar um acessório em um GLB e gerar arquivos para um jogo. Os exemplos abaixo usam a CPU e funcionam sem janela, conta ou serviço de rede.

Esta é uma versão local para Mac com Apple silicon. Não houve publicação, assinatura de distribuição nem notarização. Confira a [compatibilidade](compatibility.md), o [licença MIT ou Apache-2.0](../LICENSE-STATUS.md) e os [avisos de terceiros](../THIRD_PARTY_NOTICES.txt).

## Instalar e conferir

Abra o Terminal na pasta que contém o arquivo compactado e seu arquivo `.blake3`. Use uma cópia confiável do utilitário `b3sum` para conferir os dois inventários. Os exemplos usam `b3sum` 1.8.9, uma ferramenta externa de conferência. A primeira verificação detecta corrupção acidental no arquivo compactado. A segunda verifica o conteúdo extraído. Confirme a origem da cópia separadamente.

Execute uma linha por vez. Se houver erro de verificação, aviso do sistema ou pasta da versão já existente, pare e confira a procedência e o destino antes de continuar.

```sh
versao=ronin-forge-1.0.0-macos-aarch64
b3sum --check "$versao.tar.gz.blake3"
mkdir -p "$HOME/.local/opt"
test ! -e "$HOME/.local/opt/$versao" && tar -xzf "$versao.tar.gz" -C "$HOME/.local/opt"
cd "$HOME/.local/opt/$versao"
b3sum --check CHECKSUMS.blake3
./bin/ronin-forge --version
./bin/ronin-forge capabilities --json
```

A resposta de `capabilities` lista as operações disponíveis nesta compilação. O pacote traz o executável, o GLB do herói, receitas, exemplos de jogo, esquemas JSON e documentação. Para usar os comandos `cargo`, os scripts de desenvolvimento ou os testes de integração, obtenha o repositório completo. O pacote não inclui o workspace Rust, o projeto de testes Unity nem o validador externo Khronos.

## Criar um baú e abrir a tampa

Continue na raiz extraída. O comando `mktemp` cria uma pasta nova para os exemplos. Anote o caminho impresso. Use uma pasta permanente fora da instalação para trabalhos que deseja conservar.

```sh
forge="$PWD/bin/ronin-forge"
pasta=$(mktemp -d)
echo "$pasta"
"$forge" create examples/chest/chest.forge.json --out "$pasta/bau.forge.json" --json
"$forge" inspect "$pasta/bau.forge.json" --json
"$forge" build "$pasta/bau.forge.json" --out "$pasta/bau.glb" --json
"$forge" preview "$pasta/bau.glb" --backend cpu --time 1 --size 256 --out "$pasta/vistas" --json
```

Abra `vistas/sheet.png`. Em 1 segundo a tampa chega a 100° de abertura, mantendo a dobradiça no lugar. Cada vista também tem mapas de profundidade, normais e IDs. O arquivo `vistas/objects.json` relaciona cada ID à peça. Para comparar com a tampa fechada, repita o último comando com `--time 0` e outro nome de saída.

A [receita do baú](../examples/chest/chest.forge.json) define a largura em `width_m` e a espessura da tampa em `lid_thickness_m`. As dimensões estão em metros. Veja [modelagem](modelagem.md) para entender os pivôs e [edição por agente](agents.md) para alterar os parâmetros por lote.

## Conferir uma cópia e editar só o capacete

Use a mesma sessão. O [lote de exemplo](../examples/helmet/scale.json) identifica o nó e a revisão inicial exatos do herói incluído no pacote. Ele aumenta o capacete em 15% nos três eixos.

```sh
fonte=fixtures/generated/hero.glb
projeto="$pasta/heroi.forge.json"
lote=examples/helmet/scale.json
"$forge" import "$fonte" --out "$projeto" --json
"$forge" export "$projeto" --policy exact --out "$pasta/copia.glb" --json
cmp "$fonte" "$pasta/copia.glb"
"$forge" inspect "$projeto" --eligible-only --json
"$forge" plan "$projeto" --batch "$lote" --json
```

Quando os arquivos são idênticos, `cmp` termina sem imprimir diferenças. O planejamento mantém o documento original. Veja se `changed` contém somente `/nodes/3/scale`. A peça `Spare` usa a mesma malha e deve continuar intacta.

```sh
"$forge" apply "$projeto" --batch "$lote" --json
"$forge" export "$projeto" --policy strict --out "$pasta/editado.glb" --json
"$forge" verify "$fonte" "$pasta/editado.glb" --batch "$lote" --json
"$forge" bake "$projeto" --profile game-character --out "$pasta/personagem" --json
```

Confira `ok`, `preserved`, `losses`, `unverified` e `diagnostics`. A verificação avalia poses em instantes definidos. A [política de preservação](preservation.md) explica a cobertura e os limites.

Em outro modelo, monte um lote com o ID e a revisão retornados por `inspect`. Se houver conflito, releia o projeto e reveja a operação. Para desfazer uma edição no projeto importado, use `undo` com o caminho do projeto e `--expected-revision` seguido da revisão atual. Para refazer, use `redo` com a revisão devolvida por `undo`. Cada publicação válida gera outra revisão.

## Preparar as portas para o jogo

```sh
"$forge" bake examples/door/door.forge.json --profile game-static --out "$pasta/porta" --json
"$forge" bake examples/door/narrow.forge.json --profile game-static --out "$pasta/estreita" --json
```

Consulte `metrics.corridor` nos dois arquivos `report.json`. A passagem de 0,90 m comporta uma cápsula de raio 0,35 m com margem de 0,02 m de cada lado. A de 0,65 m fica bloqueada. O vão mínimo é 0,74 m. Mantenha `model.glb` e `model.ronin.json` juntos para o consumidor conferir a revisão. Leia [preparação para jogo](bake.md) e [colisão](collision.md).

## Usar com um agente local

Configure o cliente para iniciar o executável por caminho absoluto com `mcp --stdio --root` e o caminho absoluto de uma pasta exclusiva para o trabalho. O processo aguarda as mensagens do cliente pela entrada padrão. Copie e ajuste os três caminhos do [exemplo de configuração](../examples/mcp/codex.toml). Mantenha dados sensíveis fora dessa pasta. Consulte o [guia de agentes](agents.md) e as [precauções de segurança](../SECURITY.md).

## Resolver problemas e conservar os arquivos

| Diagnóstico | Ação |
| --- | --- |
| `E_DESTINATION_EXISTS` | Escolha um novo arquivo ou diretório de saída. |
| `E_REVISION_CONFLICT` | Inspecione novamente, compare as mudanças e refaça o plano. |
| `E_AMBIGUOUS_SELECTION` | Selecione pelo ID estável entre os candidatos. |
| `E_UNSUPPORTED_EXTENSION` | Para um GLB elegível e sem alterações, use `exact`. Consulte a [matriz de formatos](format-matrix.md). |
| `E_SOURCE_INTEGRITY` | Restaure a fonte que corresponde ao hash do documento a partir da cópia de segurança. |
| `E_VERSION` | Abra o projeto com uma versão compatível. Não altere o número no JSON. |

**Para atualizar**, faça uma cópia da pasta do projeto, inclusive `.forge`. Instale a nova versão em outro diretório, teste a cópia e atualize o caminho configurado no cliente. Para voltar, use o binário anterior e a cópia correspondente do projeto.

**Para remover**, feche os clientes, retire a configuração MCP e apague somente a pasta da versão instalada em `~/.local/opt`. Preserve os projetos, os arquivos de origem e as saídas que deseja guardar.
