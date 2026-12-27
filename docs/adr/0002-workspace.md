# 0002 · Contratos do workspace · 27/12/2026

## Ambiente

Rust 1.98.1, edição 2024, resolver 3, sem unsafe nos pacotes locais. O mínimo exercitado é 1.98.1 em macOS 27.3.1 arm64 (Apple M4, 16 GiB). Builds usam Cargo.lock. Binário e xtask iniciais em dev levaram 4,87 s com cache local de registro e sem artefatos na pasta target. A matriz CI não comprova execução nativa sem logs. Executar `cargo fetch --locked` antes de desconectar inclusive para obter dependências de outras plataformas usadas por metadata. Consultar `cargo xtask inventory` para versões, licenças declaradas e crates com links nativos ou scripts de compilação. Uso local. MIT OR Apache-2.0 é uma proposta para revisão antes de qualquer distribuição externa.

## Dados e erros

Seguir [glTF 2.0, seções 3 e 4](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html). Usar eixos de mão direita com Y para cima, metros, segundos, radianos, quaternions xyzw, vetores coluna, TRS local e global pai × local. Câmera para −Z. Frente anti-horária, inversão de orientação requer correção de winding e tangente. Guardar f32 finitos. Preservar matriz sem decompor cisalhamento. Separar posição, canto, vértice, recurso e instância. Limites têm espaço e pose. A identificação inicial associa tipo, hash de origem e índice original. Manter mapa durante a edição. Impedir escolha automática entre alvos ambíguos.

O processo retorna 0 para sucesso, 2 para contrato, 3 para origem ou seleção incompatível, 4 para validação, 5 para conflito, 6 para limite ou I/O e 7 para falha interna. stdout com um documento JSON quando solicitado. Mensagens técnicas ficam no stderr.

## Alternativas e reprodução

Avaliar a escrita tipada com gltf-json no teste de preservação. Manter um leitor independente e validador [Khronos](https://github.com/KhronosGroup/glTF-Validator) fora da aplicação final. Restaurar o validador com `npm ci --prefix tools/validator --ignore-scripts --no-audit`. O lock fixa a integridade do pacote. Para validar localmente use `node tools/validator/validate.cjs arquivo.glb '!invalido.glb'`. Sem downloads no caminho de operação.

A CLI usa clap e a saída usa serde_json. O custo de dependências com derive é de compilação. BLAKE3 identifica conteúdo e revisões. Arquivos temporários no mesmo volume permitem publicação exclusiva com tempfile. Adiar renderização gráfica e paralelismo até haver testes específicos e medidas.
