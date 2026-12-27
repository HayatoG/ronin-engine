# Consumo dos modelos de jogo

O [cliente externo](../integrations/consumer-rust) tem workspace e lockfile próprios. `cargo xtask verify-consumer` recompila e testa cada configuração separadamente. O destino padrão é uma nova pasta em `target/consumer`. O comando guarda as duas árvores de dependências, os logs e os JSONs completos para comparação.

```bash
cargo test --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime
cargo test --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features authoring
cargo tree --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime -e normal
cargo xtask verify-consumer
```

- [Runtime](../.ronin/evidence/M12/runtime-tree.txt) abre o par GLB e manifesto de [examples/game](../examples/game). Entre as bibliotecas do projeto, usa apenas `ronin-asset` e `ronin-asset-io`.
- [Autoria](../.ronin/evidence/M12/authoring-tree.txt) constrói o bundle diretamente das receitas e da fonte sintética do herói pela fachada `ronin_forge::bake`.
- A [comparação](../.ronin/evidence/M12/parity.json) verifica campos inteiros, referências, bytes, IDs, cinco instantes por clipe, limites, materiais, cantos de textura, níveis e colisores. A tolerância absoluta para floats é 0,00001. O [teste independente T17](coordinates.md) compara orientações com equações e geometria conhecidas.
- A substituição do baú simula uma mudança de ordem na tabela de nós. As duas instâncias mantêm a pose pelo ID da tampa. O cliente reporta a remoção de `keyhole` e a incompatibilidade de `latch`. Uma revisão inválida preserva o recurso e as instâncias. O T16 também troca manifestos e testa um índice inválido.

## Ensaio no Unity

O comando abaixo copia o projeto de testes e as quatro referências para um diretório temporário separado. Confere BLAKE3 antes e depois da cópia, roda o [importador glTFast](https://docs.unity3d.com/Packages/com.unity.cloud.gltfast@6.21/manual/ImportRuntime.html) e verifica o XML NUnit, os nomes dos testes e as versões dos pacotes. Use o executável do Editor 6000.7.1f1 instalado e licenciado. A primeira execução pode precisar de acesso ao registro de pacotes do Unity.

```bash
cargo xtask test-unity --editor "$UNITY_EDITOR"
cargo xtask test-unity --editor "$UNITY_EDITOR" --capture
```

O primeiro comando usa EditMode sem gráficos. O segundo pede uma sessão gráfica e valida o PNG. Os arquivos completos de diagnóstico permanecem no diretório local informado pelo comando. O [projeto isolado](../integrations/unity) é um adaptador para o perfil dos quatro exemplos. Nos níveis protegidos, os grupos de LOD reutilizam a malha base. A importação de alternativas com geometria reduzida no Unity está fora da cobertura desse ensaio.
