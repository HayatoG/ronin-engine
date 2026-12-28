# Distribuir o Ronin

O código original do Forge, da Engine e do SDK, a documentação, os modelos de projeto e os dois jogos de exemplo estão disponíveis sob **MIT OR Apache-2.0**. Escolha uma das duas licenças para os componentes Ronin que distribuir. Consulte o [escopo](../LICENSE-STATUS.md) e os textos completos de [MIT](../LICENSE-MIT) e [Apache-2.0](../LICENSE-APACHE).

## Por que duas opções

A [MIT](https://opensource.org/license/mit) permite manter um aviso curto junto com o jogo. A [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) inclui uma concessão expressa de patentes dos contribuidores dentro dos limites da seção 3 e regras de redistribuição na seção 4. A escolha acompanha a [prática do ecossistema Rust](https://rust-lang.org/policies/licenses/). Ambas permitem vender jogos sem abrir o código próprio do jogo.

## O que acompanha cada entrega

| Entrega | O que preservar |
|---|---|
| Código-fonte e SDK | `LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-STATUS.md` e os avisos aplicáveis de terceiros. |
| Forge para CPU | Os termos do projeto, `THIRD_PARTY_NOTICES.txt` e o [inventário](licenses.md) do alvo. |
| SDK para macOS | Os arquivos acima, os avisos em `bin/ronin-notices/`, `Ubuntu-Font.txt`, `notices/esbuild-runtime.txt` e as licenças de TypeScript e esbuild incluídas no kit. |
| Modelo de projeto | `RONIN-LICENSES.txt` acompanha as partes originais do Ronin. Defina os termos das suas próprias contribuições separadamente. |
| Jogo exportado | Preserve `LICENCAS.txt`, `THIRD_PARTY_NOTICES.txt` e `Ubuntu-Font.txt`. Inclua também os avisos exigidos pelos recursos adicionais do jogo. |

## Antes de distribuir um binário

- [ ] Confirme a origem, as permissões e a atribuição dos recursos adicionados. Em `forge.create`, use o campo opcional `license` para registrar os termos autorizados. `LicenseRef-Ronin-Local` indica ausência de licença de redistribuição declarada.
- [ ] Gere pacotes novos. Os arquivos binários locais dos marcos M13 e E17 e o catálogo de testes preservado no registro de transferência foram criados antes da escolha da licença.
- [ ] Refaça o inventário para a plataforma, a arquitetura e as opções de compilação escolhidas. No Forge, siga o [procedimento do inventário](licenses.md). A CLI padrão usa CPU. As opções gráficas e outros sistemas têm dependências adicionais.
- [ ] Na pasta `engine/`, `cargo xtask host-tools` gera avisos separados para o player e o SDK. Confira `missing_text` e revise cada atribuição em `supplemental_review`. A entrega E17 registrou 16 entradas suplementares de block2, dispatch, gilrs e objc2. Confira também as condições do [SDK Apple observadas pelo projeto objc2](https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md).
- [ ] Confira o manifesto, os hashes, os avisos do pacote extraído e os requisitos de assinatura do canal escolhido. Uma prévia de desenvolvimento inclui fontes e deve permanecer em ambiente privado.

Os pacotes Rust mantêm `publish = false` e as ferramentas npm mantêm `private: true`. A abertura do código no GitHub não publica pacotes em registros, lojas ou canais de entrega de binários.
