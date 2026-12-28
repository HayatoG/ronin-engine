# E21 · Módulos nativos

macOS arm64, rustc 1.98.1. A verificação usou CPU e workspaces locais com o lock da Engine. [Contrato e comandos](../../../engine/docs/adr/0008-modules.md) · [Dependências normais](core-tree.txt).

- A cópia de compilação continha Cargo.toml, Cargo.lock, rust-toolchain.toml, crates/ e xtask/ da raiz, os dois manifestos da Engine, engine/crates/ e engine/xtask/. As pastas examples/ da raiz e de engine/ estavam ausentes. O build de biblioteca sem features padrão passou.
- Em ronin-sim passaram sete testes de simulação, um de direção de dependências e um de ciclo de vida. A aresta injetada para courtyard foi recusada. O módulo de versão antiga foi rejeitado. O candidato com falha liberou sua inscrição e conservou o digest anterior. Cada demonstração recebeu os dois eventos inscritos uma vez e em ordem.
- O exemplo counter imprimiu `{"score":1}` após dois ticks com o botão pressionado. O Clippy passou em todos os alvos de ronin-sim com avisos tratados como erros.
