# Booleanas experimentais de caixas

A feature `experimental-booleans` de `ronin-geometry` habilita o módulo Rust `boolean`. O recurso permanece fora da garantia de estabilidade da v1. As entradas devem ocupar o mesmo referencial, em metros. O cliente aplica as transformações de cada caixa antes da operação.

```rust
use ronin_geometry::{boolean::{apply, Operation}, primitive};

fn tunnel() -> anyhow::Result<()> {
    let block = primitive("box", [2.0; 3], 0, &[])?;
    let cutter = primitive("box", [1.0, 4.0, 1.0], 0, &[])?;
    if let Some(mesh) = apply(&block, &cutter, Operation::Difference)? {
        mesh.validate(true)?;
    }
    Ok(())
}
```

`Union` mantém o volume de qualquer entrada. `Intersection` mantém o volume comum. `Difference` subtrai a segunda entrada da primeira. O retorno `Ok(None)` indica um sólido regularizado vazio, como a interseção de duas caixas que compartilham só uma face. Os operandos permanecem intactos.

## Perfil e algoritmo

São aceitas caixas fechadas, orientadas para fora, alinhadas aos eixos, com oito posições únicas. Cada lado precisa ter um quadrilátero ou dois triângulos com um material comum. A verificação de todas as faces impede a substituição de uma forma arbitrária por seus limites.

O algoritmo divide o espaço pelos planos originais das duas caixas, com no máximo 27 células. Classifica o interior de cada uma, emite só as fronteiras expostas e compartilha as posições dos cantos vizinhos. Cada retângulo recebe dois triângulos com orientação externa, normais planas e tangentes. Faces coplanares coincidentes favorecem o material da primeira caixa. As superfícies cortadas recebem o material da ferramenta. As coordenadas UV são recalculadas no intervalo de zero a um por retângulo. Os atributos originais por canto podem mudar.

## Recusas

- `E_BOOLEAN_PROFILE` identifica formas incompatíveis ou materiais diferentes no mesmo lado. Erros de malha aberta e orientação também podem aparecer na validação de entrada.
- `E_BOOLEAN_FRAGMENT` identifica uma célula retida menor que 0,00001 m em algum eixo. A operação é rejeitada por inteiro. Planos idênticos são unidos por igualdade exata. A subdivisão conservadora também pode recusar um recorte fino que seria possível simplificar posteriormente.
- `E_BOOLEAN_TOPOLOGY` identifica resultados que falham na validação de malha fechada, inclusive uniões que só se tocam em uma aresta ou ponto.
- `E_BOOLEAN_CAVITY` identifica a subtração de uma caixa estritamente interna. O validador atual exige volume positivo em cada componente de superfície e interpreta a casca interna como invertida. Cortes que atravessam o sólido têm cobertura própria.

## Reprodução

```sh
cargo test --locked -p ronin-geometry --features experimental-booleans
cargo clippy --locked -p ronin-geometry --all-targets --features experimental-booleans -- -D warnings
```

A suíte compara volumes analíticos e verifica em cada triângulo o lado interno, o lado externo, a coincidência da normal com a orientação da face e a área mínima. A diferença do exemplo produz 6 m³ e uma superfície conexa com um túnel. Casos adicionais cobrem coincidência total ou parcial de planos, volumes desconectados, formas rotacionadas, contatos singulares e fragmentos pequenos.
