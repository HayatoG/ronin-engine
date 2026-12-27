# Compilador TypeScript local

O compilador é usado na autoria. O player consome o JavaScript publicado e dispensa Node, npm e este diretório.

Use uma instalação local de Node e npm com suporte a lockfile v3. A partir de `engine/`, instale as dependências fixadas e execute a validação completa.

```sh
cd tools/ts
npm ci --ignore-scripts --no-audit --no-fund
cd ../..
cargo test --offline --locked -p ronin-compiler -- --include-ignored
```

O lockfile seleciona TypeScript 5.9.3 e esbuild 0.25.12. Mantenha as dependências opcionais habilitadas para instalar o executável nativo do esbuild da plataforma. A instalação precisa do registro npm ou de um cache já populado. Depois dela, a compilação usa os arquivos locais. `cargo test --offline --locked -p ronin-compiler` executa somente os testes de staging e de caminhos, sem exigir Node.

## Localização e uso

`RONIN_TS_TOOLS` pode apontar para o diretório confiável que contém `node_modules/`. Na ausência dessa variável, o compilador procura `../tools/ts` a partir da pasta do executável e depois `engine/tools/ts` no workspace. O Node deve estar no `PATH`. O compilador confere os nomes e versões instalados antes da chamada.

A API `ronin_compiler::compile(root, "src/main.ts", sdk)` retorna `Bundle { js, map }`. O JavaScript é uma IIFE com o nome global `Ronin`, alvo ES2020 e formato de módulo de origem ESNext. O mapa em separado inclui os fontes com caminhos relativos. O chamador decide onde publicar os dois arquivos. `ronin_compiler::declarations(sdk)` retorna as declarações geradas por `tsc --declaration --emitDeclarationOnly`. Para uso no editor, publique o texto como `sdk.d.ts` e associe `@ronin/sdk` a esse arquivo em `compilerOptions.paths`.

## Perfil de código e limites

- O compilador copia os módulos `.ts` regulares de `src/` para um diretório temporário. O SDK chega em memória. Configurações e scripts npm do projeto ficam fora da cópia. Um projeto pode manter regras Rust na mesma pasta.
- A análise sintática permite imports estáticos de `@ronin/sdk` e de módulos relativos dentro de `src/`. Por exemplo, `./actions` resolve `actions.ts` ou `actions/index.ts` quando houver apenas um candidato. `../shared.ts` é válido a partir de uma subpasta de `src/`.
- Links simbólicos, dependências externas, `node_modules` dentro de `src/`, declarações `.d.ts` do jogo, imports dinâmicos, `require`, referências externas por diretiva e supressão de diagnósticos são recusados.
- O perfil fixo aplica `tsc --noEmit --strict` com a biblioteca ES2020. O empacotamento usa a CLI do esbuild sem plugins. O compilador confere todas as entradas do bundle e do mapa antes de devolver os textos.
- O limite é de 256 módulos, 1 MiB por fonte, 8 MiB em conjunto, 16 níveis de diretórios e 4.096 entradas visitadas. Cada subprocesso recebe até 30 segundos. O limite do JS gerado é 16 MiB e o do mapa é 32 MiB.
- Os comandos de validação e empacotamento trabalham sem executar o jogo. A compilação usa processos locais e requer uma instalação de ferramentas confiável. Para projetos de origem desconhecida, mantenha também o isolamento de processos e de permissões do sistema operacional.
