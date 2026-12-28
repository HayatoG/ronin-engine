# Dependências, atualizações e licenças

## O que instalar

| Uso | Dependências no computador |
|---|---|
| Jogar uma distribuição local | macOS em Apple Silicon, Metal para a janela e a pasta completa do jogo. O player inclui a VM QuickJS e lê os recursos preparados. Pode rodar offline sem Node, Rust, Forge, Python, editor ou conta. |
| Criar jogos com o SDK | O [kit completo](kit.md) e Node no PATH para compilar scripts. A validação local usou Node 26.15.1. O kit inclui TypeScript 5.9.3, esbuild 0.25.12 e o binário nativo darwin-arm64, além da integração de autoria do Forge na CLI. |
| Manter o código da Engine | Checkout dos dois projetos, Rust 1.98 com Cargo, ferramentas nativas do host, Node e npm para preparar o compilador. A geração dos avisos usa Python 3.11 ou posterior, os arquivos locais das dependências e os textos de licença da instalação de Rust. |

Para atualizar o SDK, instale outra cópia em pasta separada. Aponte o PATH para o novo diretório `bin`, execute `unset RONIN_TS_TOOLS` para usar os módulos incluídos e siga o [roteiro de migração](migrations.md). Mantenha o SDK anterior até validar os projetos e saves. Evite substituir dependências isoladas em uma instalação já conferida.

## Política para quem mantém a Engine

Os procedimentos desta seção usam o checkout de desenvolvimento. O SDK instalado já inclui os executáveis. As árvores de autoria e execução devem resolver o mesmo contrato `ronin-asset` do Forge. Somente a ponte `ronin-forge-bridge` liga diretamente a biblioteca de autoria à Engine. O player usa `ronin-asset-io` para conferir o par de execução.

1. **Delimite a mudança.** Registre a motivação, versão, origem, plataforma, features, dependências transitivas, licença e efeitos esperados. Separe dependências normais, de compilação e de teste. Revise código nativo, macros procedurais, scripts de compilação e permissões antes de executá-los.
2. **Fixe a resolução.** Forge e Engine têm workspaces e arquivos `Cargo.lock` próprios. O consumidor Rust independente também possui seu lock. Atualize apenas as resoluções afetadas e confira o diff de cada uma. O código local referenciado por caminho precisa acompanhar a revisão dos fontes. O lock sozinho não o preserva.
3. **Reproduza a instalação.** A ferramenta TypeScript usa `tools/ts/package.json` e `tools/ts/package-lock.json` da Engine. Para uma troca de versão ajuste os dois, o verificador do compilador e a seleção do kit. Reinstale com `npm ci --ignore-scripts --no-audit --no-fund` em `tools/ts/`. Mantenha dependências opcionais para obter o executável nativo. O preparo inicial exige cache ou acesso às origens aprovadas.
4. **Teste a fronteira.** Com o cache preparado, execute os comandos abaixo a partir de `engine/`. A árvore do player deve excluir Forge de autoria, compilador, SDK de autoria, CLI, MCP e ferramentas de teste. A presença de bibliotecas de runtime compartilhadas é esperada.

```sh
cargo metadata --locked --offline --format-version 1 --filter-platform aarch64-apple-darwin
cargo tree --locked --offline -p ronin-player --no-default-features --features desktop,script -e normal
cargo tree --locked --offline -p ronin-cli -e normal
cargo xtask inventory
cargo xtask verify-forge
cargo xtask verify-schemas
cargo test --locked --offline --workspace
cargo test --locked --offline --workspace --no-default-features
```

Se houver mudança de contrato, revalide os dois caminhos de consumo no Forge e atualize as provas de transferência antes de aceitar o novo vínculo. Uma alteração de `Cargo.lock` da Engine pode invalidar a identidade de replays estritos. Compare as trajetórias e guarde a referência antiga. Para mudanças de desempenho, repita as [medições](profiling.md) no mesmo equipamento, perfil e cenário. Investigue aumentos reproduzíveis acima de 20% no tempo ou na memória.

Antes de montar uma entrega, execute `cargo xtask host-tools` para recompilar com remapeamento de caminhos e regenerar os avisos. Execute `cargo xtask package-smoke` em sessão gráfica no host e monte em um destino novo conforme o [guia de distribuição](package.md). Registre ambiente, versões, hashes dos executáveis e pacotes, resultados e pendências. Para outra arquitetura, sistema ou combinação de features, refaça o inventário e os testes nativos.

## Direitos e avisos

A expressão `MIT OR Apache-2.0` permite escolher uma das licenças para o código, os modelos de projeto e os exemplos originais do Ronin. Os workspaces usam `publish = false`. Os pacotes binários permanecem locais. Preserve a identificação e a licença de cada asset e confira direitos de uso e distribuição separadamente para código, fontes tipográficas, arte, efeitos e jogos derivados.

No SDK, consulte `LICENSE-STATUS.md`, `THIRD_PARTY_NOTICES.txt`, `bin/ronin-notices/`, `Ubuntu-Font.txt`, `notices/esbuild-runtime.txt` e os avisos em `tools/ts/node_modules/`. Nos jogos, mantenha `LICENCAS.txt`, `THIRD_PARTY_NOTICES.txt` e `Ubuntu-Font.txt` ao lado do executável.

O gerador de avisos confere arquivos do Cargo com os checksums do lock, seleciona dependências normais do alvo sem macros procedurais e acrescenta textos aninhados e suplementos identificados por revisão e SHA-256. No ensaio E16 para macOS arm64, a lista do player teve 226 entradas e a da CLI do SDK, 245. As duas ainda tinham 16 atribuições suplementares para revisão nas famílias block2, dispatch, gilrs e objc2. A contagem cobre a seleção Cargo daquela montagem. Revise também componentes nativos, ferramentas incluídas, atribuições e permissões dos titulares antes de propor qualquer distribuição pública.
