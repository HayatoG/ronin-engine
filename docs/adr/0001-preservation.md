# ADR 0001 — Preservação de GLB

Aceita em 27/12/2026 para M00. Reproduza com `cargo test --locked -p ronin-gltf --test raw`.

O teste `typed_roundtrip_loses_unrecognized_metadata` leu um GLB sintético com
`gltf-json` 1.4.1 e a feature `extras`. Ao serializar `Root`, os dados de
`extras` permaneceram, mas a extensão opcional `RONIN_probe` e a propriedade
adicional desapareceram. Tanto o objeto JSON quanto os bytes diferiram do
original. A leitura por `ronin_gltf::parse` reteve todos os campos e o BIN com
padding. A prova cobre essa configuração específica da biblioteca.

O importador deve manter os bytes originais imutáveis. `split` valida os
intervalos e oferece fatias emprestadas do JSON e BIN. Seguindo a
[especificação glTF 2.0, seção 4.4](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#binary-gltf-layout),
o leitor aceita chunks desconhecidos depois dos blocos conhecidos e os sinaliza
com `extra_chunks`. O modo exact usa os bytes originais. Para edição estrita,
rejeitar chunks ou extensões sem cobertura e comparar o JSON por caminhos,
mantendo BIN idêntico. A representação tipada pode ajudar na validação.
Serializá-la para exportar uma fonte importada perderia dados. Também há
risco de arredondamento de números arbitrários em `serde_json::Value`.
Manter a fonte bruta para qualquer garantia de igualdade byte a byte.

Limites iniciais do leitor estrutural — 256 MiB, 1.024 chunks, dois milhões
de valores JSON e limite de recursão padrão de serde_json. `parse_json`
recusa chaves repetidas em qualquer profundidade, inclusive grafias escapadas
equivalentes. O chamador deve limitar o tamanho antes de carregar arquivos
em memória. A validação de referências, cenas, intervalos de accessors e
imagens faz parte das etapas subsequentes.
