# Preservação seletiva de GLB

O projeto mantém uma cópia imutável por hash. Cada lote traz a revisão esperada e uma lista estrita de fatores positivos por nó rígido. O planejamento não grava arquivos. A aplicação abre a revisão sob trava, recalcula as mudanças, verifica uma candidata em memória, arquiva a geração anterior e publica o novo manifesto por último. A mesma trava serializa undo e redo. Uma gravação interrompida antes da publicação mantém a geração anterior disponível. Espaço de snapshots limitado a 256 MiB. Preserve a pasta .forge ao transportar o projeto.

Na exportação strict o patch modifica os tokens de escala. Um leitor independente reabre o resultado. A verificação compara referências, JSON por caminho e bytes completos de BIN. Para cada clipe avalia chaves e pontos médios. A tolerância de posição é 10 µm com termo relativo de 1e-5. Rotações protegidas exigem valores idênticos. Uma escala uniforme preserva o pivô e multiplica os vetores relativos a ele. A comparação de distâncias do alvo não se aplica a fatores não uniformes. Os relatórios registram a contagem total, com prévia limitada a doze instantes e oito alvos. Não há garantia para instantes entre amostras.

```sh
cargo xtask demo helmet --out target/demo/helmet
cargo run --locked -p ronin-cli -- verify target/demo/helmet/before.glb target/demo/helmet/after.glb --batch target/demo/helmet/edit.json --json
```

A primeira execução usa o diretório solicitado quando ele não existe. As seguintes informam o subdiretório criado para a execução. A validação Khronos é externa ao binário de autoria. O modo exact conserva os bytes sem certificar extensões opacas. Consulte [a análise da fixture](fixtures.md) e o [exemplo Bash](../examples/helmet/edit.sh).
