# Ronin Forge e Ronin Engine — Plano contínuo para o Codex

**Rust • Modelagem 3D nativa • Desenvolvimento de jogos por agentes • 27 de dezembro de 2026**

Este é o documento único de execução. Ele reúne os dois planos, atualiza a transição e substitui instruções anteriores para aguardar uma segunda solicitação. Não é preciso instalar duas cópias dos planos.

## Comece por aqui

Coloque este arquivo na raiz em que o Codex trabalhará. A ordem autorizada é **M00–M13, F1–F6 e E00–E17**. Ao iniciar, leia a rotina da Parte II, seção 1, antes de implementar o primeiro marco do Forge. Se o Forge estiver adiantado, identifique o último resultado comprovado e preserve-o.

```text
Leia RONIN_FORGE_ENGINE.md e as instruções aplicáveis do repositório.
Implemente os dois projetos na sequência autorizada, começando pelo estado
real deste repositório. Siga a Parte I e depois a Parte II. Preserve
as alterações existentes. Não trate os planos como software já implementado.

Ainda no início do Forge, instale a rotina de continuidade da seção 1 do
plano da Engine. Execute M00–M13, registrando evidências e retomando do
primeiro critério ainda não atendido. Se o Forge já estiver concluído,
revalide a transferência sem recriá-lo.

Quando a transferência for aprovada, mude para E00 na mesma execução,
sem pedir confirmação, sem aguardar outro prompt e sem encerrar só com
um resumo do Forge. Comece pelo teste de consumo nativo do baú e da porta.
Continue até E17, uma entrega verificável por vez. Ao faltar infraestrutura,
avance no que for independente e registre os testes realmente bloqueados.

Não substitua comportamento por mocks, não afrouxe as verificações para
passar e não publique nada externamente. A cada retomada leia o estado,
confirme os testes relevantes e prossiga sem refazer trabalho válido.
```

| Ordem | Onde trabalhar | O que precisa acontecer |
|---|---|---|
| 1 | Parte II, seção 1 | Instalar o controle de continuidade no começo do Forge, sem iniciar ainda o runtime |
| 2 | Parte I, seções 1–11 | Implementar o modelador e demonstrar preservação dos modelos |
| 3 | Parte II, seções 1.2 e 1.3 | Aprovar a transferência por testes e iniciar E00 imediatamente |
| 4 | Parte II, seções 2–10 | Desenvolver a Engine, validar criação integral de jogos por IA e empacotar |

**Retomada** — se o processo do Codex terminar, uma nova execução deve ler o cursor local e conferir a última evidência. O plano orienta o agente ativo e não mantém um processo externo em segundo plano.

---

# Parte I — Ronin Forge

Construir um modelador 3D open source que agentes consigam operar localmente, sem janela e sem dependência de um provedor de IA. O Forge deve criar modelos por operações reproduzíveis, editar partes específicas de arquivos existentes e mostrar o que mudou. O primeiro consumidor externo será um jogo na Unity. A futura Ronin Engine consumirá os mesmos dados diretamente em Rust.

**Ordem de desenvolvimento** — concluir M00–M13, validar a transferência e iniciar E00 na mesma execução. O controle de continuidade está na Parte II, seção 1. Configurá-lo já em M00.

## 1. Instrução para iniciar o Forge

Inspecionar a estrutura e as alterações locais. Se o repositório estiver vazio, inicializar um workspace Cargo. Começar por M00–M04 e demonstrar uma alteração seletiva em GLB animado, o bloqueio de uma operação insegura e o relatório de preservação. Continuar pelos demais marcos, sem interromper a implementação ao terminar o primeiro exemplo.

Registrar em `docs/progress.md` os testes, saídas, alterações e a próxima ação. Não marcar tarefas pela simples presença de arquivos ou comandos sem implementação. Quando faltar um ambiente externo, avançar com tarefas independentes, identificando as verificações pendentes.

### Entregas que orientam o projeto

| Entrega | Resultado visível | Evidência obrigatória |
|---|---|---|
| Primeira entrega, M00–M04 | Aumentar só o capacete rígido de um personagem animado | GLB válido, comparação estrutural, amostras de animação e teste negativo |
| MVP de modelagem, M05–M08 | Criar um baú modular, revisar a tampa e inspecionar o resultado com um agente | Receita reproduzível, GLB, imagens, CLI e sessão MCP |
| Candidato a integração, M09–M12 | Preparar o modelo para jogo e carregá-lo em dois consumidores | Testes de animação, LOD, colisão, cliente Rust e ensaio na Unity |
| Forge 1.0, M13 | Instalar e repetir os fluxos em uma máquina limpa | Matriz de compatibilidade, pacotes locais, documentação e relatórios |

Os nomes das APIs, comandos e releases são **contratos propostos**. Não presumir que já existem. Os limites iniciais deste documento são critérios de engenharia a testar, não medições de desempenho já obtidas.

## 2. O problema que o Forge precisa resolver

> “Aumente o capacete em 15% ao redor do próprio pivô. Preserve o rosto, os materiais, o esqueleto e os clipes. Mostre uma comparação em três poses. Se o arquivo não permitir essa alteração isolada, explique o motivo.”

A IA decide a intenção. O Forge identifica alvos, valida as pré-condições, executa operações tipadas e devolve evidências. O núcleo deve funcionar igualmente em testes locais, CI, scripts, Codex e, futuramente, Cairina. A execução de uma operação nunca exige uma chamada de IA.

### Três casos de referência

1. **Personagem importado.** O capacete é um nó rígido filho do osso da cabeça. Aplicar escala local uniforme ao capacete. Nenhuma alteração nos buffers da malha, juntas, pesos, imagens ou animações. Se o capacete fizer parte da malha deformável do rosto, a operação simples deve recusar a edição e apontar o que falta.
2. **Objeto criado do zero.** Construir um baú com base, tampa, dobradiças e fecho. A tampa gira em torno de um pivô definido. Alterar a largura, reavaliar só as dependências afetadas e exportar o movimento de abertura.
3. **Kit de cenário.** Gerar parede, vão de porta e porta como peças reutilizáveis. Medir o vão livre com a porta aberta, criar colisores separados e verificar a passagem de uma cápsula em um percurso conhecido. Este teste geométrico não exige física de jogo.

### Escopo e limites

- Primeira plataforma de desenvolvimento sugerida — macOS arm64, com CI também em Linux x86_64 e Windows x86_64. O caminho principal funciona sem monitor, GPU, Blender, Unity, rede ou credenciais após a instalação.
- Formato de intercâmbio inicial — GLB 2.0 autocontido. O formato editável do Forge guarda a receita e as referências à origem. glTF com arquivos externos entra depois do controle de caminhos.
- Priorizar modelos para jogos, especialmente objetos rígidos, cenários modulares, low poly e preservação de personagens existentes. Separar suporte a **ler, preservar, editar, visualizar e exportar** cada recurso.
- Adiar escultura avançada, retopologia geral por quads, cabelos, tecidos, autorig humanoide, compatibilidade nativa com FBX ou .blend, texto-para-3D generativo, editor visual completo e distribuição remota. Registrar cada um como evolução independente.
- Fora do Forge ficam loop de jogo, ECS, gameplay, áudio, networking, input do jogador, simulação física contínua e publicação de jogos. Uma câmera de inspeção e uma verificação de colisão estática pertencem ao Forge.

## 3. Arquitetura do workspace

Organizar por responsabilidade. Criar cada crate quando houver funcionalidade e testes reais. O binário inicial se chama `ronin-forge`. A biblioteca de dados deve permanecer pequena o suficiente para ser embutida em outra aplicação.

| Pacote em `crates/` | Responsabilidade | Dependências internas principais |
|---|---|---|
| `ronin-asset` | IDs, unidades, dados prontos para consumo, materiais, skins, animações e colisores | Nenhuma |
| `ronin-geometry` | Topologia, atributos por canto, triangulação, seleções e operações | `ronin-asset` |
| `ronin-document` | Documento editável, receitas, histórico, revisões e proveniência | `ronin-asset`, `ronin-geometry` |
| `ronin-gltf` | Leitura, escrita, preservação de dados originais e diagnóstico de formato | `ronin-asset`, `ronin-document` |
| `ronin-bake` | Gerar dados de consumo, LODs, tangentes, limites e colisores | `ronin-asset`, `ronin-document` |
| `ronin-verify` | Comparar cenas, amostrar animações, medir diferenças e verificar regras | `ronin-asset`, `ronin-document` |
| `ronin-preview` | Render CPU simples e backend wgpu opcional | `ronin-asset` |
| `ronin-forge` | Fachada Rust, comandos, transações, políticas e relatórios | Módulos acima, preview opcional |
| `ronin-cli` e `ronin-mcp` | Adaptadores de terminal e MCP via stdio | `ronin-forge` |
| `ronin-fixtures` | Gerar arquivos sintéticos, corrompidos e casos de referência | Apenas para desenvolvimento e testes |

`ronin-asset` nunca deve depender do Forge, de ECS, de formatos de arquivo, de uma janela, de tipos da Unity, de handles de GPU ou de um executor assíncrono. O renderizador consome dados publicados, sem acesso ao histórico de edição. A fachada expõe uma API única para CLI e MCP. Impedir dependências circulares com um teste sobre `cargo metadata`.

### Escolhas técnicas iniciais

| Área | Proposta e critério de adoção |
|---|---|
| Rust | Stable, edição 2024 se compatível com o ambiente, versão mínima testada, `Cargo.lock` versionado. Fixar toolchain reproduzível em `rust-toolchain.toml`. |
| Dados e contrato | `serde`, `serde_json`, `schemars`, `thiserror`, `glam`, `blake3`. Usar arrays ou tipos próprios nos limites públicos. |
| GLB | Avaliar `gltf` e `gltf-json` para leitura tipada. Manter representação bruta independente para campos e blocos que o modelo tipado não compreende. |
| Geometria | Começar com uma malha indexada e uma visão de adjacência. Adotar uma estrutura half-edge para edição local quando os testes de costuras e bordas exigirem. Avaliar bibliotecas de triangulação e simplificação com casos de referência. |
| Preview | `image` para PNG, rasterizador CPU mínimo para CI, `wgpu` e WGSL atrás de feature. Adiar interface gráfica. |
| Automação | `clap`, `tracing`, `rmcp` e runtime assíncrono apenas onde necessário. `rayon` somente após medir e manter ordem estável na saída. |
| Qualidade | `proptest`, `criterion`, testes de processo, snapshots JSON normalizados e Khronos glTF Validator independente. |

Não inventar versões de crates. Em M00 registrar versões resolvidas, compatibilidade, licença, dependências nativas, tempo de build e alternativas para componentes críticos. Uma biblioteca deve passar num teste pequeno antes de ser incorporada ao núcleo. Proposta de licença do projeto para decisão do mantenedor antes da publicação — licenciamento duplo `MIT OR Apache-2.0`. Não incorporar código de outros projetos só porque está público.

### Organização dos demais diretórios

- `schemas/` — contratos versionados do documento, operações, relatórios e manifesto de consumo.
- `fixtures/` — fontes de dados de teste pequenos, manifesto de autoria e hashes. Arquivos grandes são gerados ou obtidos opcionalmente de fontes autorizadas.
- `examples/` — receitas e comandos repetíveis de capacete, baú e porta.
- `integrations/consumer-rust/` — aplicação mínima fora do workspace, com seu próprio manifesto e teste de consumo.
- `integrations/unity/` — projeto independente de validação. Nunca modificar o jogo pessoal do desenvolvedor para rodar testes.
- `docs/adr/` — decisões de arquitetura, alternativas, impactos e data. `docs/progress.md` registra o estado real.
- `xtask/` — automação em Rust para gerar fixtures, verificar contratos, executar demonstrações e empacotar. Configurar `cargo xtask` em `.cargo/config.toml`.

## 4. Modelo de dados e contrato com a futura engine

Manter três representações com conversões explícitas.

| Camada | Dados que precisa manter | Tempo de vida |
|---|---|---|
| `SourceAsset` | Bytes originais imutáveis, hash, JSON bruto, intervalos BIN, referências, extensões e limites de importação | Fonte preservada durante a edição |
| `ForgeDocument` | IDs estáveis, árvore, modelos editáveis, parâmetros, seleções, pilha de operações, dependências e histórico | Projeto editável salvo em disco |
| `AssetBundle` | Dados validados e compactados para consumo, sem comandos nem histórico | Preview, exportação e futuro jogo |

**Fluxo de escrita** — usar alteração mínima sobre a fonte para operações compatíveis, como mudar a escala de um nó. Usar reconstrução controlada para objetos novos e edições de geometria. Cada caminho precisa declarar suas garantias. Nunca obrigar um GLB importado a passar pelo processo de otimização apenas para alterar um valor de transformação.

### Invariantes compartilhadas

- Coordenadas 3D de mão direita, eixo Y para cima, metros, segundos, radianos, quaternions `[x,y,z,w]`, vetores coluna e matriz local `T × R × S`. Matriz global igual a `pai × local`. Triângulos de frente em ordem anti-horária antes da transformação. Documentar a convenção da câmera e o tratamento da orientação invertida.
- Armazenar atributos de consumo em `f32`. Permitir `f64` nos cálculos geométricos sensíveis. Recusar NaN, infinito e resultados não representáveis. Não decompor matrizes com cisalhamento silenciosamente.
- IDs persistentes independem de nome e posição atual em arrays. Na primeira importação derivar ID de tipo, identidade da fonte e índice original. Guardar o mapeamento no projeto. Na reimportação de outra versão, pedir remapeamento explícito se a correspondência for ambígua.
- Entidades distintas para nó, recurso de malha, primitiva, material, imagem, textura, sampler, skin, animação e alvo de morph. Um nó pode instanciar uma malha compartilhada. Uma transformação de nó não deve duplicar a malha.
- Na edição de uma instância, usar cópia sob escrita dos recursos compartilhados que realmente mudam. Oferecer escopo explícito `instance` ou `all_instances`. Preservar recursos de instâncias irmãs.
- Separar posição geométrica, canto de face e vértice de renderização. Duplicar no empacotamento quando UV, normal, tangente, cor, material, pesos ou deltas exigirem. Nunca soldar apenas por posição.
- Publicar limites locais e globais com indicação de espaço e pose. Uma caixa da pose de repouso não serve como garantia de limite de todas as animações.

### API Rust proposta

O trecho ilustra os limites de responsabilidade. Transformá-lo em exemplo compilável quando os tipos forem implementados.

```rust
pub trait AssetConsumer {
    type Error;
    fn replace(&mut self, bundle: &AssetBundle) -> Result<(), Self::Error>;
}

pub trait ForgeSession {
    fn inspect(&self, query: InspectQuery) -> Result<Inspection, ForgeError>;
    fn plan(&self, batch: &EditBatch) -> Result<EditPlan, ForgeError>;
    fn apply(&mut self, plan: EditPlan) -> Result<ChangeSet, ForgeError>;
    fn bake(&self, profile: &BakeProfile) -> Result<AssetBundle, ForgeError>;
}
```

O primeiro trait fica no exemplo consumidor até surgir um segundo uso. O contrato central é o dado. `AssetBundle` deve conter versão, identidade da revisão, nós e relações pai-filho, referências a primitivas e seus atributos, índices, materiais PBR, texturas, skins, clipes, morphs, LODs, colisores e diagnósticos de cobertura. Usar slices tipados e armazenamento compartilhado imutável onde reduzir cópias. Nunca serializar a memória interna de uma struct Rust diretamente.

**Dois caminhos de integração** — em desenvolvimento, o Forge entrega o bundle em memória para ferramentas locais. Em distribuição, gerar `model.glb` e `model.ronin.json` com versão, hash do GLB, tabela de IDs para índices, colisores, LODs e dependências. O consumidor rejeita manifesto divergente, versão principal desconhecida ou índice inválido antes de substituir o modelo ativo. Adiar um formato binário proprietário até que benchmarks justifiquem sua existência.

## 5. Preservação de GLB e edição segura

Esta seção define o principal critério de qualidade. Um arquivo que abre, mas perdeu uma animação, falhou.

### Matriz de suporte inicial

| Recurso | M00–M04 | Evolução |
|---|---|---|
| GLB 2.0 autocontido, triângulos, dados sem compressão | Ler, inspecionar, copiar exatamente e alterar TRS permitido | Editar geometria em M05–M06 |
| Materiais principais, samplers, coordenadas UV e imagens PNG/JPEG | Preservar bytes e referências sem recomprimir | Visualizar e criar materiais em M07 |
| Skins, matrizes inversas de ligação, pesos e hierarquia | Preservar, validar índices e avaliar a fixture de referência | Amostragem ampliada e edição limitada em M09 |
| Clipes, morph targets, câmeras e luzes | Manter dados não afetados. Avaliar somente o subconjunto declarado pelo relatório | Ampliar testes de deformação em M09 |
| Accessors intercalados, normalizados ou esparsos | Decodificar com limites ou bloquear operações que dependam dessa leitura | Casos de regressão para cada variante antes de liberar escrita |
| Extensões desconhecidas, Draco, Meshopt e texturas comprimidas | Cópia exata de origem opaca se estruturalmente legível. Bloquear edição em modo estrito quando não for possível provar segurança | Habilitar por extensão após teste isolado |
| glTF externo e arquivos auxiliares | Diagnóstico explícito de escopo | M11, com resolução local restrita |

**Modos de saída**

- `exact` — sem alterações, devolver os bytes originais integralmente. Conferir hash. Uma cópia opaca não recebe selo de conformidade sem validação.
- `strict` — padrão para qualquer edição. Gerar uma lista de alterações autorizadas, comparar o resultado recarregado com a fonte e cancelar se um dado protegido mudou ou ficou sem verificação obrigatória.
- `derived` — criar variantes, como LOD de uma malha estática. Exigir política explícita de perdas por recurso e um arquivo de destino novo. Listar diferenças, tolerâncias e itens não avaliados. Não criar uma opção genérica de ignorar erros.

### Algoritmo para a primeira alteração seletiva

1. Validar cabeçalho, tamanho, alinhamento e intervalos dos chunks. Ler JSON com detecção de chaves duplicadas, preservar valores e metadados. Manter BIN bruto. Rejeitar inconsistências de referências e ciclos.
2. Construir os índices reversos de uso de malhas, materiais, accessors, nós em skins e canais de animação. Inspecionar extensões declaradas e caminhos afetados.
3. Resolver um ID único com revisão esperada. Para o primeiro caso aceitar um nó folha rígido, com malha, sem skin própria, sem papel de junta, sem transformação animada direta e sem matriz local. Aceitar que um ancestral seja animado. Exigir pivô na origem local.
4. Calcular `nova_escala = escala_local_atual × fator` por componente, tomando `[1,1,1]` como valor padrão. O fator desta operação deve ser positivo e finito. Não alterar vértices, posição ou rotação. Para escala negativa preexistente ou singular, devolver diagnóstico até haver cobertura dedicada.
5. Permitir somente a alteração no caminho `/nodes/<índice>/scale` e mudanças necessárias de empacotamento do JSON, tamanho e padding. Manter payload BIN idêntico. Para edição de nó com `matrix`, propor futuramente uma operação própria que preserve a representação.
6. Serializar em arquivo temporário no mesmo volume, recarregar com leitor independente quando disponível, executar comparação estrutural, amostragem e validações. Só publicar após sucesso. Garantir criação sem sobrescrever um destino concorrente.
7. Se o alvo estiver fundido ao rosto, retornar `E_SELECTION_REQUIRES_REGION`. Se for deformável, retornar `E_SKINNED_EDIT_UNSUPPORTED`. Entregar IDs candidatos e alternativas seguras. Nunca aplicar a escala ao corpo inteiro por aproximação.

### Fixture analítica para o primeiro teste

Usar geometria assimétrica e uma imagem 2 × 2 com cantos de cores distintas. A primeira junta fica na origem. A junta da cabeça está a 1,5 m em Y e o capacete fica 0,2 m acima dela, sem rotação local. No clipe de um segundo, a cabeça gira de 0° a 90° em torno de Y, com interpolação linear de rotação. A escala local original do capacete é unitária. A segunda instância é estática e deslocada para fora da silhueta do herói.

Um vértice do capacete em `[0.1, 0, 0]` no espaço local deve ir para `[0.115, 1.7, 0]` no mundo no instante inicial e `[0, 1.7, -0.115]` ao final, desconsiderando erro numérico. O pivô permanece em `[0, 1.7, 0]`. Separadamente, incluir um vértice facial com peso total da junta da cabeça e um vértice de transição com pesos de 50% por junta. Calcular os valores esperados sem reutilizar a função de deformação de produção. Usar a fixture fundida como controle negativo.

### Como provar preservação

| Parte | Teste do modo estrito |
|---|---|
| Arquivo original | Hash antes e depois igual, inclusive sob falha e cancelamento |
| JSON | Comparar objetos e arrays por caminho, aceitando apenas a lista prevista de mudanças. Sem normalizar IDs ou remover extras. |
| Geometria, imagens e animações intocadas | Bytes e referências idênticos no caminho de alteração mínima. Em reconstruções comparar atributos decodificados, ordem aplicável e referências mapeadas. |
| Skin | Mesma ordem de juntas, matrizes inversas, índices e pesos. Se matrizes estiverem ausentes, testar a semântica de identidade. |
| Animação | Mesmos canais, alvos, tempos, interpolação e valores. Medir poses em chaves, ponto médio de cada intervalo e extremos na fixture pequena. |
| Capacete | Escala local conforme pedido, pivô global fixo em cada amostra e distâncias ao pivô multiplicadas por 1,15. Verificar uma instância irmã da mesma malha. |
| Rosto e corpo | Comparar posições deformadas em espaço global nas poses verificadas, aplicando morphs antes da deformação por esqueleto. |
| Resultado | Abrir o GLB novamente. Executar validador Khronos em CI, com zero erros nas fixtures de sucesso e nenhum aviso novo sem justificativa registrada. |

Para fixtures com dimensões em metros, iniciar com erro absoluto de posição de `1e-5 m`, erro relativo de escala de `1e-5` e erro angular de `1e-4 rad`, usando o valor absoluto do produto escalar dos quaternions normalizados. Comparar floats por `abs(a-b) <= abs_tol + rel_tol * max(abs(a),abs(b))` quando aplicável. Dados que deveriam ser copiados integralmente exigem igualdade exata. Registrar tolerâncias no relatório e cobrir casos imediatamente acima e abaixo do limite. Não aumentar tolerâncias para esconder regressões.

Amostragem fornece evidência nos instantes testados. Para clipes grandes declarar o número de instantes e cobertura. Se um recurso for apenas preservado como bytes, identificá-lo assim. Não declarar que a animação foi avaliada visualmente.

## 6. Operações, receitas e automação

### Transação

Cada operação passa por resolução de alvo, análise de dependências, pré-condições, estimativa de alterações, aplicação numa revisão privada, validação e publicação atômica. O lote é indivisível. Uma falha no último item deve descartar todos os anteriores. A revisão muda somente no sucesso. Derivar a primeira revisão do hash da fonte e da versão de importação. Nas seguintes, incluir a revisão anterior e um contador crescente persistido. Desfazer cria uma nova revisão com os dados antigos, impedindo reutilizar planos vencidos. Um plano calculado em revisão antiga deve falhar com `E_REVISION_CONFLICT`.

`ForgeDocument` usa um arquivo `.forge.json` com `schema_version`, hash e caminho relativo da origem, mapa de IDs, parâmetros, grafo de dependências, operações e revisão. Manter gerações antigas recuperáveis. Escrever recursos imutáveis primeiro e trocar o manifesto de revisão por último. Para desfazer e refazer, começar com registro de operações e checkpoints periódicos, incluindo limites de memória e disco. Eliminar o ramo de refazer após uma edição nova ou preservar como ramo explicitamente nomeado.

Lote ilustrativo. Os IDs e a revisão são exemplos da saída de inspeção. O teste de ponta a ponta deve substituí-los pelos valores reais.

```json
{
  "schema_version": 1,
  "expected_revision": "rev_002",
  "policy": "strict",
  "operations": [
    {
      "op": "node.scale_local",
      "target": "node_helmet",
      "factor": [1.15, 1.15, 1.15],
      "pivot": "local_origin",
      "scope": "instance"
    }
  ]
}
```

Cada operação declara seu tipo, parâmetros, unidades, entradas lidas e alteradas, invalidações, custo estimado, efeito sobre topologia e compatibilidade com skins e morphs. Gerar documentação e schemas da mesma definição usada no executor. Rejeitar parâmetros desconhecidos em comandos de escrita. Preservar campos desconhecidos da fonte ao efetuar cópia segura.

### Grafo procedural

- Nós de criação incluem `box`, `plane`, `cylinder`, `sphere` e `profile.extrude`. Nós de edição incluem `transform`, `mirror`, `array`, `inset`, `extrude_faces`, `bevel_edges` e `assign_material`.
- O grafo é direcionado e acíclico. Validar conexões e tipos, informar o caminho do ciclo e ordenar empates por um ID estável. Sementes pseudoaleatórias são explícitas.
- A chave de cache inclui versão do algoritmo, parâmetros canônicos, hashes das entradas, sementes, unidades e perfil relevante. Excluir timestamps e caminhos absolutos. Cache local removível, com cota e escrita atômica.
- Seleções suportam IDs, grupos nomeados, material, direção de normal, região e conectividade. Toda seleção expõe contagem, limites e uma prévia. Operações destrutivas exigem cardinalidade prevista.
- Quando a topologia muda, produzir um mapa de origem para novos elementos. Se uma seleção posterior ficar ambígua, parar naquele nó com diagnóstico. Não reutilizar índices de faces desatualizados.
- Modificadores são não destrutivos até a consolidação explícita. Comparar a reavaliação parcial com a reconstrução completa nos testes.

### CLI de referência

Os comandos abaixo especificam a experiência desejada. Criar o alias `cargo xtask` em M00. A primeira demonstração automatizada deve preparar um diretório vazio e obter IDs reais por JSON. Disponibilizar exemplos equivalentes para PowerShell.

```bash
cargo xtask fixtures
cargo build --locked -p ronin-cli
cargo xtask demo helmet --out target/demo/helmet
```

Fluxo manual após M04, com `ronin-forge` instalado e `out/` vazio. O gerador de exemplos deve produzir `examples/helmet/scale.json` compatível com o fixture e a revisão inicial.

```bash
ronin-forge inspect fixtures/generated/hero.glb --json
ronin-forge import fixtures/generated/hero.glb --out out/hero.forge.json
ronin-forge plan out/hero.forge.json --batch examples/helmet/scale.json --json
ronin-forge apply out/hero.forge.json --batch examples/helmet/scale.json --json
ronin-forge export out/hero.forge.json --policy strict --out out/hero-v2.glb
ronin-forge verify fixtures/generated/hero.glb out/hero-v2.glb --batch examples/helmet/scale.json --json
```

Fluxo procedural após M08 e preparação para jogo após M10.

```bash
ronin-forge build examples/chest/chest.forge.json --out out/chest.glb
ronin-forge preview out/chest.glb --backend cpu --views front,side,top,iso --out out/views
ronin-forge bake examples/chest/chest.forge.json --profile game-static --out out/game
ronin-forge mcp --stdio --root out
```

A operação `apply` recalcula o plano e verifica a revisão sob bloqueio. Não confiar em um plano JSON fornecido pelo cliente. `export` usa somente revisões validadas. `verify` rejeita regras de alteração incompatíveis com a fonte. `build` compila a receita com a política declarada. `bake` deriva uma saída de jogo sem alterar o projeto editável.

### Relatório para a IA

Formato resumido de um erro reproduzível. Disponibilizar resultados grandes como artefatos locais paginados.

```json
{
  "schema_version": 1,
  "ok": false,
  "revision": "rev_002",
  "changed": [],
  "artifacts": [],
  "diagnostics": [
    {
      "code": "E_SKINNED_EDIT_UNSUPPORTED",
      "target": "node_body",
      "operation_index": 0,
      "message": "O alvo usa skin e não pode ser escalado como peça rígida.",
      "suggested_action": "Inspecione os filhos da junta da cabeça e selecione uma peça rígida."
    }
  ]
}
```

Em sucesso incluir `revision_before`, `revision`, `changed`, `preserved`, `losses`, `unverified`, `metrics`, `artifacts` e `diagnostics`. Incluir hashes, tempos de execução e limites aplicados. Remover campos voláteis apenas dos testes de comparação determinística. Nunca imprimir buffers de vértices completos na resposta padrão.

| Código de processo | Significado |
|---|---|
| 0 | Sucesso conforme a política |
| 2 | Uso ou contrato inválido |
| 3 | Origem inválida, recurso incompatível ou seleção ambígua |
| 4 | Preservação ou validação rejeitada |
| 5 | Conflito de revisão ou de destino |
| 6 | Limite, permissão, cancelamento ou falha de I/O |
| 7 | Falha interna inesperada |

### MCP local

Começar com `forge_capabilities`, `forge_inspect`, `forge_import`, `forge_plan`, `forge_apply`, `forge_preview`, `forge_verify` e `forge_export`. Expor operações de modelagem pelo lote tipado, evitando dezenas de ferramentas redundantes. Adicionar `forge_bake` em M10. A lista de capacidades deve distinguir o que foi compilado, o que está disponível no ambiente e o que o documento permite.

- MCP via stdio, logs no stderr, respostas do protocolo no stdout. CLI com `--json` retorna um único documento mesmo nos erros esperados. Códigos de processo da CLI não encerram o servidor a cada falha de ferramenta.
- Devolver resumos com contagens, filtros e paginação. Oferecer imagens de baixa resolução sob demanda, com limite de bytes e caminho relativo para o original.
- Limitar operações ao diretório de trabalho autorizado. Não executar shell, Python, código arbitrário de receitas ou downloads implícitos. Tratar nomes e metadados dos modelos como dados.
- Validar paridade de CLI, fachada e MCP pelo mesmo lote. Incluir cliente de integração real que negocia a conexão, lista ferramentas, produz prévia, executa uma edição, recebe erro tipado e continua respondendo.
- Em `docs/agents.md`, incluir exemplos para Codex e uma instrução curta para outros clientes. Não exigir Cairina, Alethe, SDK de provedor de IA ou servidor remoto.

## 7. Backlog de implementação

Cada marco deve entregar comportamento observável, testes automatizados e um exemplo. Os checkboxes indicam trabalho futuro. A ordem sugerida favorece uma versão utilizável cedo. Separar tarefas independentes apenas quando os contratos estiverem definidos.

### M00 — Ambiente reproduzível e decisão técnica

**Depende de** — nenhum marco.

- [ ] Configurar a rotina de continuidade da Parte II, seção 1.1, no início do workspace. Registrar a localização deste plano e a etapa M00.

- [ ] Inventariar o repositório, instruções locais, toolchains e plataformas. Criar `docs/progress.md` com o estado observado, decisões e riscos.
- [ ] Criar workspace mínimo, binário, `xtask`, versionamento comum, lints, formatação e CI da parte CPU. Configurar builds com o lockfile.
- [ ] Fazer um teste de leitura GLB com uma extensão opcional fictícia e campos `extras`. Comparar escrita tipada com bytes e objetos de origem. Registrar em ADR o caminho de preservação escolhido.
- [ ] Registrar convenções de espaço, IDs, licenças candidatas e contrato de erro. Criar `ronin-forge capabilities --json` com apenas recursos efetivos.

**Aceite** — checkout limpo compila, testes rodam sem tela, a CLI informa versão e capacidades, e um teste demonstra por que dados desconhecidos precisam de preservação explícita.

### M01 — Fixture animada e leitor somente leitura

**Depende de** — M00.

- [ ] Criar `cargo xtask fixtures` com gerador sintético independente do exportador de produção. Gerar `hero.glb` com corpo deformável, duas juntas, pesos normalizados, um morph facial, material texturizado, capacete rígido filho da cabeça, segunda instância da malha e clipe curto com pose conhecida.
- [ ] Criar também `helmet-merged.glb`, `duplicate-names.glb`, `bad-range.glb` e `unknown-extension.glb`. Documentar a resposta esperada de cada arquivo.
- [ ] Implementar leitura limitada de GLB, inspeção de cenas, índices reversos, contagem de triângulos, AABBs, lista de materiais, clips e alvos elegíveis. Exibir tudo por ID e caminho.
- [ ] Testar buffers intercalados, offsets, índices ausentes, elementos não indexados e múltiplas primitivas. Bloquear de forma explícita qualquer caso ainda sem decodificador.

**Aceite** — o validador externo aceita o herói de referência. `inspect` encontra o capacete correto sem confundi-lo com a segunda instância. Arquivo truncado ou com intervalo inválido não causa panic nem alocação desproporcional.

### M02 — Projeto salvo e exportação exata

**Depende de** — M01.

- [ ] Importar a origem para um armazenamento local por conteúdo dentro do projeto, com caminho relativo e verificação de hash. Evitar dependência do diretório atual.
- [ ] Adicionar schema e migrações de `.forge.json`, mapa de IDs e revisão inicial determinística. Recusar escrita em versões futuras desconhecidas.
- [ ] Implementar `export --policy exact`, reabertura, verificação de integridade e destino exclusivo.

**Aceite** — importar, fechar, mover o diretório do projeto, reabrir e exportar produz exatamente os bytes de entrada. Perder ou corromper a fonte gera erro acionável. O arquivo de origem nunca vira destino.

### M03 — Planejamento e primeira edição real

**Depende de** — M02.

- [ ] Implementar `node.scale_local`, lote, escopo, bloqueio por revisão, lista de caminhos autorizados e prévia do que mudaria.
- [ ] Implementar o caminho mínimo de reescrita GLB. A revisão editada é privada até as verificações estruturais passarem. Reservar a aprovação final de `strict` para M04.
- [ ] Incluir undo, redo, recuperação após interrupção, conflitos entre processos e falha do segundo comando de um lote.
- [ ] Produzir o exemplo de lote para o herói gerado. Resolver nomes duplicados por IDs, sem escolher o primeiro resultado automaticamente.

**Aceite** — `plan` não escreve no projeto. `apply` muda só o capacete, a instância irmã permanece igual, desfazer recupera a origem e reaplicar o lote antigo falha por revisão.

### M04 — Verificação e primeira demonstração completa

**Depende de** — M03.

- [ ] Implementar comparação independente de JSON, referências, hashes e dados binários. Reabrir a saída e analisar os dados novamente.
- [ ] Implementar o avaliador mínimo da fixture para TRS, hierarquia, morph, skin e interpolações usadas. Comparar com posições analíticas calculadas separadamente nos instantes conhecidos.
- [ ] Integrar Khronos glTF Validator em teste externo com versão fixada. Se indisponível localmente, registrar `unverified` e executar na CI antes de aceitar o marco. Garantir que a CLI normal não dependa de rede.
- [ ] Executar `cargo xtask demo helmet --out target/demo/helmet`. Gerar `before.glb`, `after.glb`, `edit.json`, `diff.json`, `verify.json` e `negative.json`.
- [ ] Injetar regressões propositais em cópias de teste — apagar um clipe, trocar um peso, alterar uma imagem e mover a segunda instância. Cada falha deve ser detectada pela regra correspondente.

**Aceite** — os três casos passam no teste de ponta a ponta. Edição permitida aumenta o capacete em 15%, edição do corpo é rejeitada e uma saída adulterada falha na verificação. Nenhum resultado rejeitado é publicado como válido.

**Ponto de retomada** — entregar o caminho dos artefatos, comandos e limites ao mantenedor. Se o tempo de uma sessão acabar, retomar do primeiro teste vermelho documentado, sem recriar o workspace.

### M05 — Modelagem procedural básica

**Depende de** — M04.

- [ ] Implementar posições, cantos, faces, bordas e consultas de adjacência. Validar orientação, faces degeneradas, bordas abertas, elementos soltos, não-manifold e auto-interseções quando suportadas. Diferenciar análise incompleta de resultado limpo.
- [ ] Criar primitivas parametrizadas, perfis planos simples e extrusão de perfil. Triangular polígonos côncavos simples. Rejeitar perfis autointersectantes e furos até haver suporte.
- [ ] Implementar grupos, instâncias, pivôs, transformação, espelhamento com correção de winding, repetição linear e radial e atribuição de materiais por região.
- [ ] Criar grafo de receitas, parâmetros, dependências, cache, invalidação parcial e `build`. Gerar o baú e o kit de porta em geometria simples.

**Aceite** — alterar a largura do baú reposiciona dobradiças e tampa conforme a receita. A malha local de um fecho de tamanho fixo é reutilizada. Resultado incremental e reconstrução completa coincidem. Cada peça tem ID e pivô próprios.

### M06 — Edição de malhas e modificadores

**Depende de** — M05.

- [ ] Implementar seleção por região, face, borda, material e componente conectado. Exibir quantidade e área antes de aplicar.
- [ ] Entregar em sequência `extrude_faces`, `inset`, `bevel_edges` e cortes planos. Começar por regiões manifold e casos convexos documentados. Acrescentar testes para bordas internas, espessura excessiva e autointerseção.
- [ ] Preservar atributos por canto e reconstruir somente normais e tangentes afetadas. Guardar mapeamento topológico para operações seguintes.
- [ ] Prototipar união, interseção e diferença de sólidos fechados em feature experimental. Comparar volume esperado, paredes coplanares, pequenos triângulos e normais. Só promover operações com cobertura aprovada.

**Aceite** — criar uma placa com bordas arredondadas, editar uma instância de uma caixa compartilhada e extrudar uma região sem destruir a costura UV vizinha. Operações em região incompatível são atômicas. Booleanas experimentais ficam fora do requisito de estabilidade da v1.

### M07 — Materiais, UV e previews

**Depende de** — M05 e M06.

- [ ] Implementar materiais PBR metallic-roughness, base color, emissivo, normal, oclusão, transparência, samplers e múltiplos conjuntos UV preservados. Tratar base color e emissivo em sRGB e dados de superfície em espaço linear.
- [ ] Implementar projeções planar, caixa e cilíndrica. Medir ilhas degeneradas e sobreposição de UV quando a receita exigir ilhas exclusivas. Não substituir UVs importados automaticamente.
- [ ] Gerar tangentes consistentes com os UVs e sinal de handedness. Registrar o que foi recalculado. Texturas sem mudança devem continuar com seus bytes originais.
- [ ] Produzir PNG por CPU com câmera ortográfica, profundidade, identificação de objeto, normais e visualização de seleções. Adicionar uma folha de quatro vistas e comparações antes/depois com enquadramento fixo.
- [ ] Adicionar backend `wgpu` para preview PBR offscreen, opcional. Se faltar adaptador, permitir CPU com diferenças de recurso declaradas. Compartilhar o avaliador de poses entre backends.

**Aceite** — renderizar o baú sem GPU e o capacete em três poses. Aprovar por geometria, identificação do objeto e comparações visuais tolerantes. Evitar igualdade pixel a pixel entre GPUs. Incluir uma demonstração Metal no Mac quando houver hardware disponível.

### M08 — Interface completa para agentes e MVP

**Depende de** — M04 e M07.

- [ ] Implementar servidor MCP, schemas, paginação, filtros e descoberta de recursos. Fornecer configuração de exemplo com caminhos substituíveis para Codex.
- [ ] Expor consultas pequenas, por exemplo “quais peças rígidas estão ligadas à cabeça?” e “quais regiões mudaram?”. Implementar por filtros tipados, sem exigir compreensão de linguagem natural dentro do Forge.
- [ ] Criar `cargo xtask demo chest` e um teste real de processo MCP que constrói o baú, altera só a tampa, pede preview e exporta GLB.
- [ ] Registrar bytes trafegados, número de chamadas, duração e pico de memória. Comparar a inspeção resumida com a cena inteira. Não anunciar economia de tokens sem medição no cliente correspondente.

**Aceite** — um agente novo consegue descobrir operações, criar, revisar e exportar usando a documentação pública. Um cliente automático reproduz o mesmo fluxo sem IA nem credenciais. O MVP já pode ser utilizado para produzir assets estáticos.

### M09 — Personagens, rigging e animação

**Depende de** — M04 e M07. Pode evoluir junto de M08 após o contrato de operações estabilizar.

- [ ] Ampliar o avaliador para `STEP`, `LINEAR` e `CUBICSPLINE`. Tratar rotação, normalização dos quaternions, escala temporal das tangentes cúbicas, amostras fora dos limites e tempos não uniformes.
- [ ] Validar juntas, inverse bind matrices, múltiplos conjuntos de influências, pesos normalizados, deltas de morph e múltiplas primitivas. Nunca truncar influências silenciosamente.
- [ ] Implementar criação explícita de hierarquia de juntas, edição de clipes TRS, fixação de acessório rígido a junta e alteração local de uma região deformável com topologia constante, restrita ao perfil testado.
- [ ] Para editar uma região deformável, operar na pose de referência, manter a associação de vértices e pesos e declarar como os deltas dos morphs serão tratados. Recusar mudanças incompatíveis. Regenerar atributos derivados apenas quando permitido.
- [ ] Animar a tampa do baú de 0° a 100° e exportar um clipe de abertura. No herói, testar um acessório rígido acompanhando a mão.
- [ ] Investigar transferência de pesos e deltas por projeção baricêntrica em ramo experimental. Medir erro em poses, distância de projeção, regiões sem correspondência e articulações próximas. Não liberar redução de topologia de personagem no modo estrito por padrão.

**Aceite** — o baú abre sem deslocar a dobradiça, o acessório acompanha a junta, a edição regional de referência mantém os vértices protegidos dentro da tolerância em todas as poses amostradas e uma região ambígua falha antes de escrever.

### M10 — Preparação de assets para jogos

**Depende de** — M06 a M09.

- [ ] Criar `BakeProfile` com limites de triângulos, materiais, dimensões de imagem, quantidade de influências, erros permitidos e suporte do consumidor. Perfis iniciais `game-static` para peças rígidas, inclusive com clipes de transformação de nós, e `game-character` para malhas deformáveis. Conservar pivôs, hierarquias e clipes nos dois perfis. Impedir consolidação de peças cujas transformações variem separadamente.
- [ ] Implementar LODs para sólidos rígidos protegendo limites de materiais, costuras UV, silhueta e bordas marcadas. Usar proporções iniciais de 100%, 50% e 25% como alvos configuráveis. Reportar a contagem atingida e motivo de interrupção.
- [ ] Gerar colisores de caixa, esfera, cápsula e envoltória convexa em espaço local. Separar recursos visuais e de colisão. Implementar teste do corredor da porta com larguras suficientes e insuficientes, usando cápsula e margem explícitas.
- [ ] Produzir `AssetBundle`, GLB, manifesto e relatório. Registrar relações de LOD no manifesto e manter o nível principal visível por padrão no GLB. Evitar desenhar todos os níveis simultaneamente em importadores genéricos.
- [ ] Medir aproximação geométrica bidirecional por amostragem, erro de silhueta e mudança de limites. Registrar resolução e número de amostras. Marcar o resultado como estimativa.

**Aceite** — uma cena com instâncias não duplica recursos desnecessários. O manifesto resolve cada nó, LOD e colisor. Uma porta estreita falha no teste de passagem. O perfil de personagem preserva a malha base quando simplificação segura estiver indisponível.

### M11 — Interoperabilidade, robustez e desempenho

**Depende de** — M08 e M10.

- [ ] Adicionar glTF com buffers e imagens locais, com resolução restrita à raiz. Cobrir nomes Unicode, espaços, caminhos relativos, referências ausentes e arquivos grandes.
- [ ] Verificar extensões individualmente e publicar a matriz de suporte. Adicionar OBJ estático opcional só após os testes GLB. Não fazer de FBX uma dependência para concluir o Forge.
- [ ] Executar testes aleatórios, fuzzing local dos próprios leitores e testes de interrupção, cache frio/quente e gravação concorrente.
- [ ] Medir e corrigir alocações desnecessárias, cópias de texturas e reconstruções integrais. Otimizar operações de maior custo comprovado antes de adicionar paralelismo.
- [ ] Validar migração de pelo menos uma versão antiga de projeto sintético e recusa segura de uma versão mais nova.

**Aceite** — apresentar relatório de benchmarks reproduzível, falhas diagnosticadas sem perda de arquivos e testes dos formatos declarados na matriz de plataformas.

### M12 — Prova de integração sem construir a engine

**Depende de** — M09 a M11.

- [ ] Criar consumidor Rust independente com duas configurações. A configuração `runtime` lê manifesto e GLB por adaptador separado, sem crates de autoria. A configuração `authoring` usa a fachada para obter o mesmo bundle em memória.
- [ ] Garantir que o leitor de runtime possa ser separado de `ronin-gltf` caso este dependa de `ronin-document`. Extrair `ronin-asset-io` com dependência apenas de `ronin-asset` e bibliotecas de leitura, ou implementar um adaptador leve no exemplo. Não duplicar regras de negócio.
- [ ] Em ambas as configurações, instanciar a cena em memória, resolver referências, amostrar um clipe, calcular limites e verificar colisores. Comparar resultados por ID e tolerâncias, inclusive texturas e orientação.
- [ ] Simular troca de revisão do baú. Uma atualização válida troca o asset por inteiro e preserva instâncias compatíveis. Uma inválida mantém a revisão funcional. Emitir IDs removidos e mudanças incompatíveis.
- [ ] Em projeto Unity isolado, fixar uma versão de editor disponível e um importador glTF compatível, começando pelo glTFast. Importar GLB, adaptar eixos uma única vez e aplicar o manifesto com um script C# de teste.
- [ ] Executar testes EditMode de dimensões, pivôs, escala em metros, juntas, materiais, animação da tampa, LOD e colisores. Capturar imagens em sessão gráfica separada quando necessário. Registrar comando, versões, plataforma e logs.

**Verificação mínima do consumidor** — manter a raiz do workspace independente deste projeto de teste. Criar o lockfile do consumidor e executar os comandos na raiz do Forge.

```bash
cargo test --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime
cargo test --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features authoring
cargo tree --locked --manifest-path integrations/consumer-rust/Cargo.toml --no-default-features --features runtime -e normal
```

**Aceite** — cliente Rust externo funciona com e sem autoria. `cargo tree` do perfil runtime confirma ausência de CLI, MCP, edição de malhas, renderizador e engine. O ensaio Unity é uma evidência independente. Se faltar instalação ou licença do editor, deixar essa linha como pendente e disponibilizar o projeto de teste pronto para execução.

### M13 — Empacotamento e encerramento do Forge 1.0

**Depende de** — M00 a M12.

- [ ] Gerar pacotes locais por plataforma, checksums, fontes de exemplo e instruções de instalação, atualização e remoção. Documentar assinatura e notarização apenas quando realizadas.
- [ ] Incluir README em inglês, guia em português, CONTRIBUTING, segurança, licenças aprovadas, compatibilidade, changelog e demonstrações de linha de comando. Validar disponibilidade dos nomes antes de eventual publicação.
- [ ] Executar as demonstrações com o binário empacotado em diretório vazio. Verificar modo offline, inclusive ausência de dependência implícita do repositório.
- [ ] Gerar `docs/engine-handoff.md` com contrato, limitações, testes, versões, medições, decisões em aberto e recomendações para o futuro repositório da Engine.

**Aceite** — lista de liberação da seção 10 preenchida com links para evidências, sem declarar plataformas não testadas. Com o Forge pronto, aplicar imediatamente a transferência F1–F6 da Parte II, seção 1.2. Seguir para E00 após aprovação técnica automática.

## 8. Qualidade, limites e desempenho

### Conjunto mínimo de regressão

| ID | Caso | Oráculo de sucesso | Marco |
|---|---|---|---|
| T01 | Importar e exportar sem edição | Hash do GLB igual | M02 |
| T02 | Capacete rígido compartilhado | Só uma escala local muda, irmã intacta | M04 |
| T03 | Capacete fundido ao rosto | Erro de região, zero alteração publicada | M04 |
| T04 | Nomes repetidos e seleção por nome | Lista de IDs candidatos, nenhuma escrita | M03 |
| T05 | Dois clientes editam a mesma revisão | Um sucesso, um conflito, documento válido | M03 |
| T06 | Alteração do segundo comando falha | Lote integralmente revertido | M03 |
| T07 | Remoção de clipe ou troca de peso | Comparador aponta o caminho exato | M04 |
| T08 | Malha aberta, normal invertida e costura UV | Diagnóstico e política por operação | M06 |
| T09 | Cache parcial e reconstrução completa | Mesmos dados semânticos e IDs | M05 |
| T10 | Preview sem display ou adaptador | PNG CPU legível e dimensões esperadas | M07 |
| T11 | Mesmo lote por CLI e MCP | Resultado equivalente, logs fora do protocolo | M08 |
| T12 | Morph combinado com skin e animação cúbica | Poses comparadas a referência independente | M09 |
| T13 | LOD com bordas e materiais protegidos | Respeita limites ou informa por que parou | M10 |
| T14 | Porta de 0,90 m e de 0,65 m, cápsula de raio 0,35 m, margem lateral 0,02 m de cada lado | Passa na primeira e bloqueia na segunda, com vão vertical livre e porta totalmente aberta | M10 |
| T15 | Dados truncados, profundidade extrema, caminho externo e imagem excessiva | Falha limitada e informativa, sem efeitos parciais | M11 |
| T16 | Manifesto de outra revisão | Consumidor recusa e mantém recurso anterior | M12 |
| T17 | Conversão de coordenadas | Fixture assimétrica orientada, normais e winding corretos nos dois consumidores | M12 |
| T18 | Instalação fora do repositório | Demonstrações reproduzidas com pacote local | M13 |

Gerar casos sintéticos de autoria própria no repositório. Para ampliar cobertura, selecionar modelos do catálogo da Khronos, conferir a licença individual e registrar URL, autoria, licença e hash em `fixtures/manifest.json`. Nunca transformar um arquivo privado do jogo em fixture pública. Manter casos mínimos que reproduzam cada bug corrigido.

### Limites iniciais para o perfil local de agentes

Valores configuráveis de partida para impedir consumo de recursos sem controle. Medir com o corpus real antes de estabilizar os padrões.

| Recurso | Limite de partida | Ao exceder |
|---|---|---|
| Documento de entrada | 256 MiB por arquivo | Informar tamanho e configuração relacionada |
| Imagens decodificadas | 8192 px por lado e 512 MiB acumulados | Recusar antes de alocar a imagem completa |
| Hierarquia e grafos | 256 níveis, 100 mil nós | Rejeitar profundidade excessiva e ciclos |
| Geometria gerada | 5 milhões de triângulos por trabalho | Estimar antes de expandir e conferir durante a operação |
| Lote e resposta | 256 ações, 64 KiB de resumo JSON | Rejeitar lote excessivo ou paginar a resposta |
| Tempo | 60 s por trabalho MCP por padrão | Cancelamento cooperativo e descarte da revisão temporária |

Validar contagens e multiplicações com aritmética verificada, inclusive `byteOffset`, `byteStride`, índices esparsos e tamanhos de imagens. Bloquear URIs de rede, caminhos absolutos externos, travessia de diretório e escape por links simbólicos. Trabalhar com arquivos abertos de forma restrita à raiz e sem confiar apenas em prefixos de string. Evitar substituição entre verificação e gravação. Em falha manter a última revisão íntegra. Um limite de tempo cooperativo exige pontos de cancelamento no processamento. Não prometer isolamento de processo sem implementá-lo.

### Medições reproduzíveis

- Criar `cargo xtask bench-assets` com cenas geradas de 10 mil, 100 mil e 1 milhão de triângulos, uma com centenas de instâncias e uma animada. Incluir um caso com texturas grandes para medir cópias.
- Usar build release, registrar commit, lockfile, sistema, CPU, memória, GPU, backend, threads e versão do Rust. Medir abertura, inspeção, alteração seletiva, reconstrução completa, preview 512 × 512 e exportação.
- Executar três aquecimentos e no mínimo 20 repetições para operações curtas. Medir cenários frios e quentes separadamente. Reportar mediana, p95, pico de RSS, tamanho da saída e taxa de acertos do cache.
- Estabelecer a primeira linha de base em cada máquina. Abrir investigação para regressão repetida acima de 20% em tempo ou memória no mesmo host. Não comparar tempos absolutos de runners diferentes como critério de falha.
- No MacBook Air M4 com 16 GB, medir especialmente memória de pico e tempo para uma pequena edição de um arquivo já aberto. No PC com Ryzen 7 5700X3D e RTX 2060, separar custo de CPU, upload e renderização. Se essas máquinas estiverem indisponíveis, indicar a configuração efetivamente medida.
- Meta funcional independente do tempo — alterar a escala de um nó não dispara decodificação de imagens, simplificação ou reconstrução da malha. Demonstrar com contadores internos e teste de regressão.

## 9. Rotina para o Codex e CI

### Verificações em cada entrega

Executar os comandos já disponíveis. Introduzir os demais no marco correspondente. Um comando inexistente ou ignorado não conta como teste aprovado.

```bash
cargo fmt --all -- --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --no-default-features --locked
cargo xtask fixtures
cargo xtask check-schemas
cargo xtask demo helmet --out target/demo/helmet
cargo xtask demo chest --out target/demo/chest
cargo xtask verify-assets
```

- `xtask` deve usar diretórios temporários novos a cada execução. Se o diretório final já contiver dados, criar subdiretório por execução e imprimir a localização. Nunca limpar arquivos alheios.
- `check-schemas` regenera em pasta temporária e detecta divergência com contratos versionados. `verify-assets` roda o validador externo nas saídas válidas e confirma as falhas esperadas dos arquivos negativos.
- Criar jobs separados para CPU sem display, features gráficas, integração MCP, contratos externos e empacotamento. Testes do workspace devem gerar seus próprios dados temporários sem depender de `xtask fixtures` executado anteriormente.
- Fixar versões das ferramentas externas e verificar a integridade dos downloads na preparação do ambiente. Manter os testes locais principais independentes de serviços, provedores ou cobrança.
- Rodar a matriz CPU em Linux, macOS e Windows. Separar compilação cruzada de execução nativa. Não considerar wgpu/Metal testado porque a compilação terminou. Registrar indisponibilidade de GPU explicitamente.
- Executar integração do consumidor externo com os dois comandos de teste de M12. Salvar a árvore de dependências com e sem autoria. A matriz Unity é independente dos testes Cargo.
- Gerar relatório de licenças e avisos de dependências com ferramentas apropriadas, por exemplo `cargo-deny`. Revisar bindings nativos e riscos de distribuição antes de incorporá-los.

### Registro de continuidade

Ao concluir uma tarefa, atualizar `docs/progress.md` com esta estrutura. Marcar `feito` somente com evidência. Quando o repositório e o plano divergirem, preservar o trabalho existente e documentar a decisão adotada.

```markdown
## M03 — Planejamento e primeira edição real

- Estado — em andamento
- Entregue — listar comportamento realmente disponível
- Evidência — comandos executados, resultado e caminho do relatório
- Falhas pendentes — teste, mensagem, ambiente e tentativa de correção
- Decisões — ADRs e limitações conhecidas
- Próxima ação — primeiro teste ou implementação específica a retomar
```

Durante a implementação, não ocultar falhas removendo testes, desativando validadores ou classificando perdas como avisos. Se uma dependência bloquear um caminho, isolar a integração, registrar um caso reproduzível e prosseguir nas tarefas independentes. Alterações incompatíveis de contrato exigem exemplo de migração e teste contra a versão anterior.

## 10. Critério de saída do Forge e início da Ronin Engine

A próxima etapa já está autorizada na Parte II. Revisar as evidências, executar a verificação F1–F6 e iniciar a Engine na mesma sessão. Funcionalidades experimentais fora do escopo de lançamento não bloqueiam a transição.

### Checklist para a transição

- [ ] O Forge cria o baú, edita o herói e prepara o kit de porta sem editor gráfico.
- [ ] O GLB original permanece recuperável e nenhuma perda de atributo protegido passa silenciosamente.
- [ ] CLI e MCP usam a mesma implementação, com documentação e exemplos reproduzíveis.
- [ ] Os dois modos do consumidor Rust concordam sobre os recursos, transformações, materiais, poses, LODs e colisores dentro dos limites declarados.
- [ ] O perfil runtime funciona sem compilação das bibliotecas de autoria, MCP ou interface visual.
- [ ] O teste Unity tem resultado e ambiente registrados. Se pendente, declarar a integração com Unity não verificada. Essa pendência não invalida uma prova Rust concluída.
- [ ] Há uma versão identificável do contrato de assets, regras de compatibilidade, corpus de regressão e procedimento de migração.
- [ ] Os modos de instalação e operação offline foram testados nas plataformas anunciadas. Limites experimentais estão destacados.
- [ ] O documento de transferência aponta arquivos, APIs, testes, resultados, riscos, decisões de licença e problemas abertos.

### Primeiro experimento reservado para a Engine

No workspace definido pela rotina de continuidade, carregar o kit de porta e o baú pelo contrato publicado. Criar instâncias do mesmo recurso, tocar o clipe de abertura e trocar a revisão do asset sem reiniciar a cena. Continuar pelos marcos E00–E17. O Forge seguirá utilizável como ferramenta independente.

## 11. Referências técnicas para implementação

Consultar a especificação para decisões normativas. Confirmar a API exata da versão fixada no projeto e registrar desvios em ADRs.

| Referência | Onde aplicar |
|---|---|
| [Khronos — especificação glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html) | Coordenadas, chunks GLB, accessors, materiais, skinning, morphs e animações |
| [Khronos — glTF Validator](https://github.com/KhronosGroup/glTF-Validator) | Verificação independente das entradas e saídas |
| [Khronos — glTF Sample Assets](https://github.com/KhronosGroup/glTF-Sample-Assets) | Corpus complementar e atribuição por modelo |
| [Documentação de gltf](https://docs.rs/gltf/latest/gltf/) e [gltf-json](https://docs.rs/gltf-json/latest/gltf_json/) | Leitura Rust e avaliação do caminho de escrita |
| [wgpu](https://wgpu.rs/) | Backend gráfico opcional e testes de renderização |
| [SDK oficial de MCP para Rust](https://github.com/modelcontextprotocol/rust-sdk) | Servidor, negociação, transporte e testes de cliente |
| [Unity glTFast](https://github.com/Unity-Technologies/com.unity.cloud.gltfast) | Ensaio externo de importação na Unity |

---

# Parte II — Ronin Engine

**Objetivo** — entregar uma game engine 3D open source em Rust que permita a um agente criar, jogar, observar, corrigir, testar e empacotar jogos pelo terminal ou MCP. A modelagem 3D acontece no Ronin Forge, integrado como biblioteca Rust. A primeira prova será um jogo curto em terceira pessoa, construído e testado pelo mesmo conjunto de ferramentas disponível a qualquer agente.

## 1. Ordem de execução contínua

O prompt inicial é o bloco “Comece por aqui” no início deste arquivo. A rotina abaixo começa em M00. A implementação da Engine começa assim que a entrega do Forge passar pelos testes obrigatórios.

### 1.1 Instalar a continuidade no início do Forge

Estas são tarefas administrativas do fluxo de trabalho. A implementação da Engine só começa após a transferência. Se o Forge já existir, acrescentar a rotina sem reiniciar M00. Se faltar o plano do Forge e também não houver uma entrega verificável dele, identificar essa dependência antes de fazer suposições sobre seu código.

- [ ] Identificar a raiz real do Forge, os workspaces Cargo, a localização dos planos e o comando `cargo xtask` existente. Se o Forge estiver na raiz, criar a Engine futuramente em `engine/` como workspace independente, excluído do workspace pai. Se já houver diretórios irmãos, mantê-los e registrar os caminhos relativos.
- [ ] Criar `docs/ronin-run.md` com os caminhos dos planos, o comando de retomada e a ordem M00–M13 → E00–E17. Se for útil, adicionar uma referência curta a esse arquivo nas instruções locais do projeto, preservando as demais. Não modificar instruções globais.
- [ ] Manter `docs/progress.md` para o Forge, `engine/docs/progress.md` para a Engine na disposição sugerida e `.ronin/run.json` para o cursor local. No plano unificado, identificar as partes por título e marcos. Não depender de números de linha.
- [ ] Estender o `xtask` do Forge com `ronin status`, `ronin verify-handoff` e `ronin advance`. Os três comandos devem usar os mesmos dados de estado. O primeiro é somente leitura. O segundo gera evidências. O terceiro move o cursor uma única vez se os testes estiverem válidos.
- [ ] Criar um teste de transição com dados sintéticos, separado da transferência real. Cobrir Forge incompleto, prova vencida, aprovação, repetição e interrupção entre alteração do cursor e início da Engine.

Exemplo de estado inicial para um repositório novo. Escrever de forma atômica com exclusão mútua, revisão e recuperação do último JSON válido.

```json
{
  "schema_version": 1,
  "revision": 1,
  "phase": "forge",
  "milestone": "M00",
  "status": "in_progress",
  "forge_root": ".",
  "engine_root": "engine",
  "last_verified": null,
  "handoff": null,
  "next_action": "Inspecionar o workspace e validar a leitura GLB",
  "blocked_checks": []
}
```

Não fazer do JSON a autoridade sobre testes. A partir de M01, `last_verified` registra marco, hash dos insumos relevantes, comando e caminho da evidência. Se o arquivo estiver ausente ou corrompido, reconstruir a posição pelos relatórios e testes do repositório. Nunca recomeçar um projeto concluído só porque a máquina mudou.

### 1.2 Condições objetivas para passar do Forge à Engine

O Codex deve implementar essas verificações antes de encerrar M13. Em uma entrega do Forge anterior a este plano, completar apenas as lacunas reais. Usar os nomes reais do manifesto Cargo e registrar qualquer diferença em `docs/engine-handoff.md`.

| Verificação obrigatória | Evidência exigida |
|---|---|
| F1 · Conclusão do Forge | M00–M13 avaliados, build local limpa, testes CPU, schemas, promoção de pacote local e relatório M13. Nenhuma falha interna de preservação ou contrato em aberto. |
| F2 · Dados nativos | Localização de `ronin-asset`, `AssetBundle` e ponto de entrada de autoria. Manifesto da versão de consumo, revisão e convenções de espaço documentados. |
| F3 · Consumo independente | Os dois testes M12, `runtime` e `authoring`, executam e os resultados por ID coincidem. A árvore de runtime não contém modelador, MCP ou renderizador do Forge. |
| F4 · Conteúdo de referência | Herói com capacete rígido e animação, baú com pivô e clipe, porta larga e estreita, GLBs, manifestos, receitas, checksums e atribuições disponíveis. |
| F5 · Falhas controladas | Modelo adulterado, manifesto incompatível e edição inválida rejeitados. Última revisão íntegra permanece utilizável. |
| F6 · Transferência | `docs/engine-handoff.md` e `.ronin/evidence/forge-handoff.json` apontam para os resultados, revisão da fonte, lockfile, perfis, tolerâncias, incompatibilidades e verificações externas pendentes. |

Uma verificação externa indisponível, como Unity licenciada ou Metal em uma máquina Linux, permanece como pendência explícita. Permitir a transição quando todos os requisitos internos F1–F6 estiverem demonstrados e as únicas pendências forem específicas de outros ambientes. Manter a respectiva alegação de suporte pendente até a execução real. Um teste executado e reprovado por divergência dos dados compartilhados exige correção. Não classificá-lo como indisponível.

**Matriz de decisão do controlador**

| Situação observada | Próxima ação automática |
|---|---|
| Cursor ausente, Forge incompleto | Recuperar último marco válido e continuar o próximo teste M |
| Forge concluído, transferência sem evidência | Revalidar F1–F6. Nunca criar uma segunda cópia do Forge. |
| Transferência aprovada, Engine ainda ausente | Gravar E00 e iniciar código e teste de consumo nativo |
| Cursor já em E00, diretório incompleto | Retomar o primeiro teste, sem executar novamente a inicialização destrutiva |
| E01 ou posterior, mudança no contrato | Revalidar somente as dependências afetadas e manter o progresso da Engine |
| Duas execuções disputam o cursor | Apenas a detentora do bloqueio escreve. A outra relê o estado e evita trabalho duplicado. |
| Interrupção ou cancelamento pelo usuário | Conservar o checkpoint, parar e respeitar a próxima instrução do usuário |

### 1.3 O que fazer no instante da transição

Executar da raiz do Forge, depois que os comandos estiverem implementados.

```bash
cargo xtask ronin status --json
cargo xtask ronin verify-handoff --out .ronin/evidence/forge-handoff.json
cargo xtask ronin advance --from M13 --to E00 --json
```

1. `verify-handoff` executa verificações locais e confere as evidências externas necessárias. Associa o resultado ao conteúdo do contrato, código relevante, receitas e lockfile. Desconsidera timestamps e o próprio cursor. Registra a saída de cada comando. Um arquivo de aprovação escrito manualmente não basta.
2. `advance` verifica o relatório sob bloqueio, recusa dados vencidos e escreve `phase=engine`, `milestone=E00`, `status=in_progress` e a primeira ação da Engine. Uma segunda chamada idêntica informa que a mudança já ocorreu, sem desfazer progresso.
3. **Na mesma sessão**, ler o relatório, abrir o diretório da Engine, iniciar E00 e escrever o primeiro teste de integração nativa. O primeiro resultado após M13 deve incluir código real da Engine ou um bloqueio técnico reproduzível.
4. Se F1–F6 falharem, continuar no Forge e corrigir a primeira causa. Se uma quebra aparecer depois, criar uma correção limitada no Forge, repetir as verificações afetadas e retomar o marco atual da Engine.
5. Quando um marco da Engine passar, gravar evidência e avançar para o próximo elegível. Em E17, encerrar com `status=completed` somente se os testes obrigatórios do perfil declarado passarem. Registrar separadamente a matriz de plataformas.

**Limite operacional** — o Markdown orienta uma execução ativa. O `xtask` controla o estado e verifica os pré-requisitos. Ele não inicia um agente por conta própria. Se a sessão terminar por limite, reinicialização ou cancelamento, uma nova execução do Codex ou um orquestrador local deve ler `docs/ronin-run.md` e o cursor. A integração opcional com Cairina pode consumir o JSON. Não criar agendamentos, loops de reinício, consumo de API ou execuções externas implícitas.

**Prompt de retomada** — “Leia `docs/ronin-run.md` e o plano correspondente. Confira o último resultado com evidências e execute a próxima ação pendente até concluir os marcos autorizados, incluindo a transição do Forge para a Engine.”

## 2. Produto e escopo

A primeira versão deve permitir o ciclo completo em uma máquina de desenvolvimento. Uma pessoa descreve o jogo. O agente cria o projeto, modela os objetos, programa as regras, monta as cenas, envia inputs reais, mede resultados, observa imagens, corrige problemas e produz uma build local. A pessoa pode abrir o jogo a qualquer momento. Um jogador não precisa de Codex, do Forge, de uma conta, de um modelo de IA nem de um editor.

| Entrega | Marcos | Resultado verificável |
|---|---|---|
| Continuidade nativa | E00–E01 | Carregar modelos do Forge em Rust, trocar uma revisão válida e rejeitar outra sem perder estado |
| Jogo sem janela | E02–E04 | Entrar na sala, pegar a chave, abrir a porta e o baú e registrar vitória por inputs |
| Jogo visível | E05–E07 | Mesmo jogo em 3D, personagem animado, câmera, HUD, áudio e captura offscreen |
| Criação por agentes | E08–E11 | SDK TypeScript, edição de cenas, Forge no mesmo processo, CLI e MCP com revisão e rollback |
| Depuração autônoma | E12–E14 | Replay, diagnóstico visual e testes em lote com correção verificada |
| Distribuição | E15–E17 | Empacotar, instalar e testar o jogo em desktop sem ferramentas de autoria |

**Prioridade de plataforma** — macOS arm64 no MacBook Air M4 e Linux x86_64 para automação, com Windows x86_64 como alvo desktop desde os primeiros builds. Separar compilação, teste nativo e medição gráfica por plataforma. Preservar um caminho futuro para Android e Web, sem bloquear a v1 em exportação móvel, WebAssembly ou consoles.

**Escopo inicial** — 3D estilizado, 2,5D com câmera ortográfica, cenas pequenas e médias, jogos single-player, animação, física, interação, salvamento, HUD e áudio. Adiar MMO, editor visual completo, física distribuída, streaming de mundo aberto, renderização cinematográfica e serviço de hospedagem. Os testes de agentes locais fazem parte da v1.

## 3. Arquitetura de execução

### 3.1 Separação dos processos e perfis

| Perfil | Quem usa | Dependências intencionais | O que deve funcionar |
|---|---|---|---|
| `sim` | CI, agentes, testes rápidos | Núcleo, ECS, colisão, gameplay, assets de runtime | Executar ticks sem janela, adaptador gráfico, dispositivo de áudio ou servidor |
| `capture` | Verificação visual | `sim` + renderer offscreen | Capturar cor, profundidade e IDs sob demanda sem janela |
| `desktop` | Jogador | `sim` + renderer, janela, input e saída de áudio | Jogo instalável e offline |
| `authoring` | Agente em desenvolvimento | Fachada da Engine, edição de cenas e Forge nativo | Alterar assets, reavaliar, simular e salvar sem editor |
| `agent` | Codex, Cairina e outros clientes | Adaptadores CLI/MCP sobre autoria e testes | Descobrir recursos, executar operações e ler evidências |

Os perfis são conjuntos de dependências e funcionalidades. Não confundir com os perfis de otimização `dev` e `release` do Cargo. Construir o jogador em invocação isolada com dependências de runtime. Não usar uma compilação do workspace inteiro para comprovar que as ferramentas de autoria foram excluídas.

**Headless e captura** — simulação pura deve funcionar em CI sem GPU. Renderização offscreen ainda precisa de backend gráfico compatível ou adaptador de software disponível. Quando faltar, devolver `E_NO_RENDER_ADAPTER` com capacidades reais. Uma miniatura de asset do Forge pode auxiliar diagnóstico, mas jamais vale como screenshot do jogo.

### 3.2 Workspace Cargo sugerido

Criar crates progressivamente. Manter módulos internos juntos até existir uma fronteira de dependência ou de teste que justifique separá-los. `ronin-asset` permanece propriedade do Forge e é compartilhado por referência.

| Pacote | Responsabilidade |
|---|---|
| `ronin-core` | IDs, relógio de ticks, RNG com semente, erros, eventos e contratos comuns |
| `ronin-assets` | Registro de recursos da Engine, handles com geração, loader de runtime e revisões |
| `ronin-world` | ECS, transformações, ciclo de vida, relação pai-filho e comandos enfileirados |
| `ronin-scene` | Cenas, prefabs, overrides, migrações e instanciação |
| `ronin-physics` | Rapier 3D isolado, consultas, sensores e controlador de personagem |
| `ronin-animation` | Poses, hierarquia, clipes, skinning, morphs e eventos |
| `ronin-sim` | Agendamento fixo, regras de execução, snapshots e execução sem janela |
| `ronin-render` | Extração de quadro, wgpu, shaders WGSL e captura offscreen |
| `ronin-platform` | winit, relógio real, superfícies, teclado, mouse, controle e arquivos do usuário |
| `ronin-ui` e `ronin-audio` | HUD, menus, ações semânticas, mixer e backend silencioso |
| `ronin-script` | Host do gameplay em JavaScript, limites e integração do SDK TypeScript |
| `ronin-player` | Binário distribuível que reúne os módulos de jogo e lê o pacote final |
| `ronin-forge-bridge` | Conexão de autoria com o Forge, recompilação incremental e validação |
| `ronin-authoring` | Sessão editável, histórico, lotes e reconciliação com o mundo em execução |
| `ronin-testkit` | Cenários, asserções, gravação, métricas e minimização de falhas |
| `ronin-agent`, `ronin-cli`, `ronin-mcp` | API comum e transportes. O binário público se chama `ronin`. |
| `xtask` | Verificações, demos, geração de schemas, benchmarks e empacotamento local |

`ronin-asset` no singular é o contrato do Forge. `ronin-assets` no plural gerencia recursos em execução. Se essa semelhança causar conflitos, usar `ronin-asset-store` para o segundo, sem renomear o contrato do Forge. Cada workspace mantém seu lockfile. Usar `cargo metadata` para impedir duas versões incompatíveis do contrato.

### 3.3 Decisões técnicas a confirmar em testes curtos

| Área | Escolha inicial | Verificação antes de ampliar |
|---|---|---|
| Núcleo | Rust stable, edição e versão mínima compatíveis com o Forge | Build reproduzível com lockfile em todos os ambientes disponíveis |
| ECS | `bevy_ecs` como biblioteca isolada | Executar agendamento sem plugins de janela ou renderização e manter IDs persistentes próprios |
| Matemática | `glam` compatível com Forge, tipos explícitos nas fronteiras | Escala, quaternions, matrizes e unidades coincidem nos dois consumidores |
| Gráficos | `wgpu` + WGSL e `winit` para janela | Renderizar uma cena com e sem superfície, lidar com resize e suspensão |
| Física | `rapier3d`, passo fixo e ordem controlada | Teste de repetição no mesmo ambiente e erro da trajetória em ambientes diferentes |
| Script | TypeScript tipado, bundle JS na autoria, QuickJS por `rquickjs` no jogo | Carregar exemplo sem Node no jogador, medir custo, controlar memória e interromper loop |
| Áudio | Avaliar `kira` atrás de adaptador | Um evento dispara uma vez, inclusive após pausa. Simulação não abre dispositivo. |
| Ferramentas | `serde`, `schemars`, `clap`, `tracing`, `rmcp` e `blake3` | Mesmo comando produz a mesma evidência por Rust, CLI e MCP |

Em E00, registrar ADRs com versões efetivamente resolvidas, MSRV, licenças, backends, custos de compilação e decisão de continuidade. Reutilizar escolhas do Forge quando couber. Não fixar números de versão inventados. Evitar runtime assíncrono no loop de simulação e acoplamento do mundo ao editor.

## 4. Integração nativa com o Ronin Forge

### 4.1 Dois caminhos para o mesmo asset

**Autoria** — abrir o `ForgeDocument` usando a fachada Rust, resolver IDs e revisão, planejar mudanças, aplicar em uma revisão privada e chamar `bake`. O resultado é um `AssetBundle` imutável em memória. Validar o pacote, preparar sua representação de execução e só então trocar a revisão ativa. Uma edição local comum não abre outro executável, não usa MCP internamente e não precisa escrever ou reler um GLB intermediário.

**Jogador** — carregar `model.glb` e `model.ronin.json` já preparados pelo Forge, ou os mesmos bytes dentro do pacote de jogo. Usar o leitor de runtime aprovado em M12. Validar versão principal, associação entre arquivos, índices, referências, limites e integridade antes de produzir o mesmo `AssetBundle`. Preservar o Forge como ferramenta independente.

**Regra de dependências** — descobrir o nome do crate e a assinatura real no handoff. Se M12 deixou um leitor apenas no exemplo, extrair o leitor testado para `ronin-asset-io` ou adaptador mínimo compartilhado. Evitar uma segunda interpretação de GLB na Engine. Diferenças de convenção devem ter um único adaptador documentado e coberto por teste.

Exemplo de dependência apenas para a disposição em que o Forge está na raiz e a Engine em `engine/`. Os caminhos ficam em `engine/Cargo.toml` e são relativos a esse arquivo. Criar somente entradas comprovadas no repositório.

```toml
[workspace.dependencies]
ronin-asset = { path = "../crates/ronin-asset" }
ronin-forge = { path = "../crates/ronin-forge" }
```

Somente `ronin-forge-bridge` consome a fachada de autoria. A aplicação final consome o leitor e o contrato. O workspace da Engine deve ter seu próprio `.cargo/config.toml` para que `cargo xtask` não execute por engano o alias do Forge. Validar os comandos com diretório de trabalho explícito.

### 4.2 Recursos, identidade e troca de revisão

Distinguir quatro identificadores. `AssetId` identifica o recurso lógico através das revisões. `RevisionId` identifica seu conteúdo. `PartId` mapeia nós e peças aos IDs persistentes do Forge. `EntityId` identifica uma instância no mundo. O ID interno do ECS não deve aparecer em saves, comandos de agente ou arquivos de cena.

```rust
pub struct PreparedAsset {
    pub asset_id: AssetId,
    pub revision: RevisionId,
    pub bundle: std::sync::Arc<AssetBundle>,
    pub bindings: PartBindings,
}

pub trait AssetSource {
    fn prepare(&self, request: &AssetRequest) -> Result<PreparedAsset, AssetError>;
}

pub trait AssetRegistry {
    fn stage(&mut self, candidate: PreparedAsset) -> Result<SwapPlan, AssetError>;
    fn commit_at_tick(&mut self, plan: SwapPlan, tick: Tick) -> Result<AssetDiff, AssetError>;
}
```

Essas interfaces são propostas para o adaptador da Engine. Ajustar ao contrato real. Converter o exemplo em teste compilável. Não criar uma cópia local de `AssetBundle`. Não exigir que o contrato público conheça handles do ECS, texturas da GPU ou corpos do Rapier.

1. **Preparar em segundo plano.** Verificar hash, referências, skins, morph targets, clipes, materiais, LODs, colisores, dependências e compatibilidade do perfil. Calcular diferença por ID estável e listar partes removidas.
2. **Planejar reconciliação.** Preservar transformações das instâncias, overrides compatíveis, estado do gameplay e tempo normalizado do clipe pelo ID. Política inicial para peça ou junta em uso removida — recusar e indicar dependentes.
3. **Preparar recursos.** Construir estruturas físicas e, se necessário, uploads gráficos antes de tocar no mundo ativo. Aplicar somente se a revisão esperada continuar vigente. Descartar candidato obsoleto.
4. **Trocar no limite de tick.** Atualizar vínculos de todas as instâncias afetadas em uma única transação. Não combinar o colisor antigo com a malha nova. Manter recursos anteriores até o fim dos quadros que os utilizam.
5. **Reverter em falha.** Cancelar o lote, manter a revisão funcional e preservar o arquivo fonte. Para alterações que também persistem no Forge, usar revisão preparada em diretório temporário e marcador de confirmação recuperável. Se a fachada atual só mutar em disco, acrescentar a menor extensão transacional necessária no Forge.
6. **Registrar.** Emitir revisão anterior e nova, IDs alterados, custo de preparação, tick de ativação e validações. Replay registra o evento e o hash do conteúdo ou invalida a execução quando não conseguir recuperar a revisão.

### 4.3 Teste de fronteira obrigatório

Montar duas instâncias do mesmo baú. Uma está aberta em 60% e a outra fechada. Alterar a largura no Forge. As duas recebem a geometria nova, continuam em posições diferentes e mantêm seus estados. Depois remover a dobradiça referenciada em uma cópia. A troca deve falhar com `E_PART_IN_USE`, sem alteração do mundo ativo. Repetir com um manifesto que aponta para outro GLB.

Comparar os dois caminhos com as tolerâncias aprovadas pelo Forge. Na ausência de valor mais específico, começar com `1e-5 m` para posição e `1e-4 rad` para rotação nas fixtures métricas. Exigir igualdade de IDs e referências. Registrar qualquer diferença com o caminho do atributo. A comparação deve incluir uma fixture assimétrica, o herói animado e a porta com colisor.

## 5. Mundo, projetos e simulação

### 5.1 Projeto de jogo

`ronin new shrine --template third-person` cria uma pasta sem instalar dependências globais. O gerador deve validar cada modelo de projeto em CI a partir de um diretório vazio. Para o primeiro teste, também fornecer `--template empty`, sem gameplay predefinido.

| Caminho no projeto do jogo | Conteúdo |
|---|---|
| `ronin.toml` | Versão do formato e SDK, ponto de entrada, frequência, cena inicial e perfis |
| `assets/source/` | Receitas editáveis do Forge e referências a fontes locais autorizadas |
| `assets/manifest.json` | IDs lógicos, hashes de origem, perfis de bake e dados de licença |
| `scenes/` e `prefabs/` | Documentos JSON editáveis, entidades, componentes e alterações de instância |
| `src/` | Lógica TypeScript e módulos de regras |
| `input/` | Mapeamento de ações semânticas para teclado, mouse, controle e futura camada touch |
| `tests/` | Cenários de entrada, invariantes, seeds, expectativas de desempenho e referências visuais |
| `.ronin/` | Cache descartável, locks, revisões privadas e resultados de testes separados das fontes |
| `dist/` | Pacotes locais finais, fora do versionamento normal |

Manifesto mínimo proposto para o jogo de referência. A versão do SDK selecionada deve ser validada contra a instalação.

```toml
[project]
schema_version = 1
id = "shrine"
entry_scene = "scenes/courtyard.scene.json"

[simulation]
tick_hz = 60
seed = 48291

[gameplay]
language = "typescript"
entry = "src/main.ts"
sdk_major = 1

[assets]
manifest = "assets/manifest.json"
```

Toda cena aceita um subconjunto documentado dos componentes registrados. Começar por `Transform`, `Parent`, `Renderable`, `Collider`, `RigidBody`, `Camera`, `Light`, `Animator`, `Interaction`, `Script` e `Tag`. Cada tipo declara defaults, unidades, intervalos, referências, campos editáveis e política de persistência. Proteger componentes internos contra escrita arbitrária.

```json
{
  "schema_version": 1,
  "scene_id": "courtyard",
  "entities": [
    {
      "id": "reward_chest",
      "components": {
        "Transform": {
          "translation": [0, 0, -6],
          "rotation_xyzw": [0, 0, 0, 1],
          "scale": [1, 1, 1]
        },
        "Renderable": { "asset": "chest_oak" },
        "Collider": { "source": "asset" },
        "Animator": { "clip": "open", "autoplay": false },
        "Interaction": { "action": "open", "range_m": 1.5 }
      }
    }
  ]
}
```

O exemplo é um recorte válido com dependência no manifesto. Adicionar validação de componentes obrigatórios, referências ausentes, ciclos de parentesco e prefabs recursivos. Resolver overrides em ordem fixa — padrão do componente, prefab base, variante e instância. Expor a origem de cada valor em `inspect`. Migrar arquivo antigo em cópia antes de substituir a revisão ativa.

### 5.2 Relógio fixo e ordem de sistemas

A unidade de gameplay é o tick de simulação, inicialmente 60 por segundo. O tempo de apresentação varia. O perfil desktop acumula tempo real e produz interpolação visual entre estados. Definir limite de recuperação por quadro, registrar atraso e evitar saltos silenciosos. O perfil de teste avança o número solicitado de ticks sem esperar o relógio da máquina.

1. Aplicar transações preparadas, ativar revisões e consumir fila de eventos externos no começo do tick.
2. Ler o quadro de input. Distinguir pressionar, manter e soltar. Converter dispositivo ou replay para as mesmas ações.
3. Executar timers, regras e scripts de pré-física. Ordenar efeitos por prioridade explícita, ID de entidade e sequência local.
4. Aplicar forças, movimento do controlador e atualização de corpos cinemáticos. Executar física uma vez por passo planejado.
5. Ordenar contatos, sensores e consultas. Executar interações, dano, inventário, objetivos e scripts de pós-física.
6. Atualizar animação, matrizes globais, vínculos de acessórios e estado de interface. No MVP, o controlador define deslocamento e os clipes de locomoção são in-place.
7. Consolidar criação e remoção de entidades, eventos de áudio e mudança de cena em barreiras documentadas. Calcular digest, verificar invariantes e publicar snapshot de leitura.
8. O renderer consome o último estado publicado. Som, renderização e tempo de compilação não decidem resultados de gameplay.

**Reprodutibilidade** — a garantia inicial cobre o mesmo executável, plataforma, perfil, versões de scripts e assets, seed e sequência de entradas. Guardar esse conjunto no cabeçalho do replay. Não declarar igualdade bit a bit entre M4 e x86_64 sem testes específicos. O modo de referência usa ordem estável, um fluxo de RNG por subsistema e paralelismo físico controlado. Proibir dependência da iteração de mapas não ordenados e do relógio real em regras reproduzíveis.

**Digest** — serializar campos autoritativos em ordem de IDs e componentes, normalizar representações admitidas e rejeitar números inválidos. Incluir RNG, timers, filas futuras, estado de scripts e estado físico relevante. Excluir FPS, câmera puramente visual, endereços de memória e timestamps. Ao divergir, emitir primeiro tick divergente, entidade, caminho do campo e valores observados. Um hash igual dos dados públicos não certifica o estado interno completo do solver.

### 5.3 Saves, replays e checkpoints

- **Save portátil** — estado lógico versionado, cena, posição, inventário, objetivos, referências e versões de conteúdo. Escrever por arquivo temporário, manter uma revisão recuperável e testar migrações. Recriar recursos de GPU e ECS na leitura.
- **Replay** — configuração inicial, seeds, hashes e ações por tick, inclusive alterações de versão admitidas. Deve executar desde o início sem renderização ou dispositivo de input.
- **Checkpoint rápido** — aceleração opcional de depuração. Só habilitar retomada acelerada quando um teste comparar o sufixo completo da simulação com e sem restauração, incluindo contatos persistentes, RNG, timers e scripts. Se o backend não expuser estado suficiente, repetir desde o início e informar o custo.
- **Busca temporal** — `seek` restaura o checkpoint válido anterior ou a origem e reproduz até o tick solicitado. Nunca obter o passado invertendo a física. Permitir ramificar o replay para testar um input alternativo sem alterar a gravação original.

## 6. Programação de jogos por IA

### 6.1 SDK de gameplay

O núcleo da Engine é Rust. A interface principal para um agente escrever jogos será TypeScript estrito com tipos gerados a partir dos contratos da Engine. Manter a API Rust para extensões nativas e cenários de referência. Não expor ponteiros, referências mutáveis prolongadas ao ECS nem handles da GPU aos scripts.

- Instalar ferramentas de compilação localmente com lockfile na autoria. Usar `tsc --noEmit` para tipos e um empacotador como esbuild para produzir JavaScript compatível com a VM escolhida. Fixar target e lista de imports suportados. Validar bundle real em QuickJS.
- Embutir o JS já compilado no pacote final. O jogador não instala Node, TypeScript, pacotes npm ou componentes do Forge. Se a VM for trocada, manter testes de compatibilidade do SDK.
- Inicialmente expor módulos tipados de ações, tempo em ticks, entidades, consultas, eventos, animação, UI, áudio, inventário e persistência. Preferir consultas em lote e buffer de comandos a chamadas Rust ↔ JS por vértice ou por componente.
- Estado persistente fica em componentes serializáveis. Proibir dependência de variáveis globais mutáveis nos exemplos reproduzíveis. Gerar erros com arquivo e linha do TypeScript pelo mapa de origem.
- Limitar memória, tempo de execução, profundidade, tamanho de fila e quantidade de comandos. Injetar RNG e tempo da simulação para o perfil de teste. Excluir acesso direto a sistema de arquivos, rede, processos, imports externos e extensões nativas não declaradas.
- Tratar limites da VM como defesa em profundidade. Para executar projetos desconhecidos, isolar o processo com recursos do sistema, sem credenciais do agente e com diretórios mínimos. Não executar automaticamente scripts de instalação de terceiros.

Exemplo de API desejada. Gerar os tipos e transformá-lo em teste de compilação e gameplay. A ação de interação deve vir de alvo válido, alcance e linha de visão calculados pela Engine.

```typescript
import { defineGame } from "@ronin/sdk";

export default defineGame({
  onInteract(ctx, event) {
    if (event.target !== "reward_chest") return;
    if (!ctx.flags.get("gate_open")) return;
    if (ctx.flags.get("chest_open")) return;

    ctx.flags.set("chest_open", true);
    ctx.animation.play(event.target, "open");
    ctx.inventory.add(event.actor, "seal", 1);
    ctx.events.emit("seal_collected", { actor: event.actor });
  }
});
```

Definir visibilidade das escritas dentro do mesmo tick. Leituras do callback seguinte devem enxergar as mudanças já confirmadas ou usar uma operação atômica de reivindicação. Testar duas interações simultâneas e rollback se a concessão da recompensa falhar. Nenhum erro da VM pode deixar `chest_open=true` sem o item.

### 6.2 Edição durante a execução

Para uma mudança de script, compilar em revisão temporária, executar verificação de tipos e teste curto, inicializar nova VM e migrar apenas estado declarado. Substituir no limite de tick. Se a migração falhar, manter a VM anterior. Para mudanças de cena, gerar patch por ID. Guardar separadamente alterações no documento e alterações transitórias da sessão de jogo.

**Desfazer** restaura uma revisão de autoria com nova identidade de revisão. **Reiniciar cenário** retorna à condição inicial de teste. **Rebobinar** reproduz um histórico gravado. Manter comandos separados e testar que uma ação não apaga dados das outras.

### 6.3 Contrato de agentes e ferramentas

Uma fachada Rust deve validar e executar todas as operações de edição e teste. A CLI `ronin` e o MCP via stdio são adaptadores da mesma fachada. Facilitar adoção com arquivo `AGENTS.md` gerado para novos jogos, referência curta, exemplos por gênero e schemas consumíveis. Não exigir um plugin exclusivo do Codex.

| Grupo MCP proposto | Operações e evidências |
|---|---|
| `ronin_capabilities`, `ronin_help` | Versões, perfis instalados, limites, grupos e schema de uma operação |
| `ronin_project`, `ronin_check` | Criar, abrir, validar cenas, tipos, scripts, dependências e recursos |
| `ronin_query`, `ronin_plan`, `ronin_apply` | Filtrar entidades, simular o efeito de um lote e aplicar com revisão esperada |
| `ronin_forge` | Descobrir operações do Forge, abrir receita, inspecionar, modificar, validar, preparar e associar à cena |
| `ronin_session`, `ronin_input`, `ronin_step` | Abrir mundo isolado, enviar inputs, avançar ticks, pausar e encerrar |
| `ronin_observe`, `ronin_capture` | Estado resumido, eventos desde um cursor, screenshot, profundidade e mapa de IDs |
| `ronin_test`, `ronin_replay` | Executar cenários, comparar versões, minimizar falhas e buscar o primeiro tick divergente |
| `ronin_profile`, `ronin_build` | Medir gargalos e criar pacote local com manifesto de verificações |

Cada chamada declara `project_id`, `session_id` quando aplicável, `expected_revision` para mutações, limite e ID de requisição. Comandos de infraestrutura são descobertos antes de abrir projeto. Para escritas repetidas, uma chave de idempotência deve devolver o resultado anterior ou recusar conteúdo diferente. Expirar sessões ociosas sem apagar arquivos persistidos.

A CLI avulsa pode operar em arquivos para comandos pontuais. Para várias chamadas interativas, implementar sessão local por processo persistente com canal IPC local de acesso restrito, ou manter a sessão dentro do processo MCP. Nunca supor que a memória de um processo CLI sobreviva ao próximo comando. Executar o mesmo teste em chamadas separadas de CLI e em conexão MCP persistente.

```json
{
  "schema_version": 1,
  "project_id": "shrine",
  "request_id": "door-fix-01",
  "expected_revision": "scene_r18",
  "operations": [
    {
      "op": "forge.set_parameter",
      "asset_id": "gate_frame",
      "expected_asset_revision": "frame_r7",
      "parameter": "clear_width_m",
      "value": 0.9
    },
    {
      "op": "asset.rebuild_and_bind",
      "asset_id": "gate_frame",
      "scope": "all_instances"
    }
  ]
}
```

Exemplo de falha informativa do teste anterior à correção. As medidas abaixo são valores da fixture planejada.

```json
{
  "schema_version": 1,
  "ok": false,
  "code": "E_PASSAGE_BLOCKED",
  "scene": "courtyard",
  "entity": "gate_frame",
  "tick": 184,
  "measurements": {
    "clear_width_m": 0.65,
    "capsule_radius_m": 0.35,
    "margin_per_side_m": 0.02,
    "required_width_m": 0.74
  },
  "artifacts": ["run-17/replay.json", "run-17/contacts.json"],
  "suggested_action": "Inspecione o vão e os colisores da porta aberta."
}
```

Incluir nas respostas gerais `ok`, `code`, `revision`, `changed`, `diagnostics`, `artifacts`, `metrics` e `unverified`. Resumir por padrão, paginar listas e devolver imagens mediante solicitação. stdout fica reservado ao JSON ou ao protocolo. Logs no stderr. Definir códigos de saída 0 sucesso, 2 contrato, 3 recurso incompatível, 4 validação ou teste reprovado, 5 conflito, 6 I/O ou limite e 7 falha interna.

### 6.4 Ciclo obrigatório para mudanças feitas por IA

1. Ler o objetivo e converter em critérios mensuráveis antes de alterar código. Registrar `game-spec.md` e cenários de aceitação versionados. Tratar exploração estética, diversão e decisões subjetivas como julgamento humano opcional.
2. Consultar capacidades, identificar recursos e obter estado resumido. Salvar a execução de referência e fixar as seeds do problema.
3. Criar uma revisão de trabalho. Inspecionar dependências e impacto. Não editar o jogo de produção em outro diretório nem alterar conteúdo privado externo.
4. Editar via arquivos declarativos ou operações suportadas. Rodar tipos, schemas, validação de assets e testes curtos antes do jogo completo.
5. Jogar pelo caminho real de input e coletar evidências. Consultas privilegiadas podem observar o mundo. Teleporte, atribuição direta de progresso e controle de estado ficam restritos à preparação explícita de fixtures.
6. Comparar com a referência. Em falha, reduzir o caso, corrigir a causa e repetir. Não remover testes, mudar a recompensa, desabilitar colisões ou estreitar o personagem para mascarar a falha da porta.
7. Confirmar a revisão apenas se as verificações passarem. Interromper tentativas repetidas sem progresso, guardar o menor caso e seguir com tarefas independentes. Informar o limite atingido.
8. Gerar build e relatório de reprodução. Nenhum serviço de LLM faz parte do jogo final. Uma sessão MCP de teste programada sem modelo comprova as ferramentas, mas a demonstração final também precisa de uma execução conduzida por um agente real.

**Vários agentes** — manter um escritor por revisão confirmada e permitir cópias isoladas para mundo, gameplay, arte e QA. Detectar interseções de entidades, propriedades, assets e dependências da receita. Mesclar alterações independentes somente após reaplicar os testes no estado combinado. Um conflito retorna os dois valores e o ID afetado. Cairina pode orquestrar estes clientes no futuro, sem ser dependência da Engine.

## 7. Jogo de referência — Santuário do Ronin

Construir uma experiência original curta em terceira pessoa com assets derivados das fixtures do Forge. O personagem entra em um pátio, recolhe uma chave, destranca o portão, atravessa o vão, abre um baú e leva o selo ao altar. A vitória exige todas as interações na ordem correta. O desafio valida o conjunto da Engine sem exigir um jogo comercial.

### 7.1 Cenário de aceitação

| Elemento | Configuração inicial |
|---|---|
| Herói | Origem `[0,0,4]`, frente em −Z, cápsula de raio 0,35 m, altura total 1,80 m, velocidade máxima de referência 3 m/s |
| Chave | Centro em `[0,0,2]`, interação a até 1,5 m, consumo único |
| Portão | Parede em Z=0, altura livre 2,3 m, entrada frontal, folha com colisor que acompanha a abertura |
| Vão de teste | 0,65 m para reproduzir a falha e 0,90 m após correção. Margem lateral de 0,02 m de cada lado. Largura mínima 0,74 m. |
| Baú | `[0,0,-6]`, posição acessível, tampa gira de 0° a 100°, entrega um selo apenas uma vez |
| Altar | `[3,0,-6]`, vitória ao entregar o selo. Não permitir entrega duplicada. |
| Apresentação | Câmera de perseguição, luz direcional, materiais PBR básicos, indicação de interação, objetivo atual, áudio de feedback e tela de vitória |

A parede deve impedir contorno lateral na fixture. Deixar corredor livre após a abertura. Considerar espessura da folha, inclinação e posição real do colisor no momento da medição. Para o teste básico usar chão plano e impedir salto por cima da barreira. Guardar o perfil do controlador e o mapa de inputs junto com o replay.

### 7.2 Três execuções obrigatórias

**A. Regressão conhecida** — usar a porta de 0,65 m. Confirmar que o agente pega a chave, abre a folha e permanece fisicamente bloqueado. O teste da jornada deve falhar no objetivo de atravessar. O teste negativo de diagnóstico deve passar por reconhecer o bloqueio, com contatos e medida do vão.

**B. Correção** — enviar ao Forge a mudança de largura para 0,90 m, regenerar geometria e colisor, conferir o diff e executar novamente a mesma lista de entradas desde a condição inicial. Congelar hashes dos scripts, inputs, regras, cápsula e condições de vitória. Permitir mudança apenas na revisão do portão e dependentes previstos. Registrar a primeira diferença esperada nas trajetórias. Isto é uma comparação entre revisões, distinta de um replay estrito da mesma build.

**C. Regressão depois da correção** — entregar o selo, salvar, fechar e reabrir. Repetir interação com o baú. O inventário não duplica itens nem concede nova vitória. Rodar com diferentes cadências de apresentação e a mesma sequência por tick. A lógica de referência mantém o resultado.

### 7.3 Contrato de cenário

O formato deve admitir sequências curtas, ações mantidas e expectativas temporais. Começar com o teste mínimo abaixo, que tenta interagir com o portão sem pegar a chave. A fixture `locked_gate` inicia o herói dentro do alcance, sem itens. O jogo completo sempre começa na entrada do pátio.

```json
{
  "schema_version": 1,
  "id": "locked_gate",
  "fixture": "locked_gate",
  "seed": 48291,
  "max_ticks": 120,
  "inputs": [
    { "tick": 10, "action": "interact", "value": 1 },
    { "tick": 11, "action": "interact", "value": 0 }
  ],
  "assertions": [
    { "kind": "event_count", "name": "gate_denied", "equals": 1 },
    { "kind": "flag_at_end", "name": "gate_open", "equals": false },
    { "kind": "event_count", "name": "victory", "equals": 0 }
  ]
}
```

Gravar a sequência completa de vitória como arquivo de inputs obtido em uma versão larga da porta. Reaplicar na variante estreita e na corrigida, com mesmas condições iniciais. Estabelecer limite inicial de 1.800 ticks. Não ajustar os inputs entre as duas variantes. Um controlador de teste pode ajudar a descobrir a sequência, mas o artefato final deve ser reproduzível por ações normais sem acesso privilegiado.

## 8. Backlog executável da Engine

Cada marco deve terminar com código, comandos reproduzíveis, testes, resultado de aceitação e próximo passo. Registrar o primeiro teste que falhou e seu resultado após a correção. Os sinais de aceite não são declarações de que já existe software pronto.

### E00 — Abrir o workspace e cruzar a fronteira do Forge

**Pré-requisito** — transferência F1–F6 aprovada.

- [ ] Ler os caminhos e APIs comprovados em M12–M13. Inspecionar o consumidor nativo existente. Executar novamente seu teste mais curto e recuperar artefatos exatos.
- [ ] Inicializar o workspace mínimo da Engine, com lockfile, alias local de `xtask`, teste de fronteira e perfis CPU. Não mover o Forge, duplicar suas bibliotecas ou reutilizar a árvore de dependências de um editor.
- [ ] Escrever primeiro um teste que consome o baú em memória e pelo manifesto de distribuição. Comparar IDs, matrizes, dimensões, clipe e pivô. Repetir com a porta e avaliar abertura em três instantes usando o avaliador compartilhado ou a referência do Forge.
- [ ] Registrar em `engine/docs/forge-contract.md` os nomes, versões, dependências, perfil de bake e compatibilidade real verificada.

**Aceite** — `cargo xtask verify-forge` a partir da Engine produz um relatório com os dois caminhos. O teste falha se o vínculo com o Forge for removido ou se o arquivo de manifesto estiver trocado. Este é o primeiro resultado esperado imediatamente após o Forge.

### E01 — Registro, identidades e atualização nativa

**Depende de** — E00.

- [ ] Implementar registro de assets, dependências reversas, handles geracionais, deduplicação, referências e liberação após o último consumidor.
- [ ] Implementar `AssetSource` para autoria e runtime. Confirmar a separação por `cargo tree` do consumidor mínimo em build própria.
- [ ] Implementar preparação, troca atômica, reconciliação e rollback do teste de dois baús da seção 4.3. Usar instâncias de dados simples antes do ECS. Repetir posteriormente com animação real e GPU.
- [ ] Medir custo de troca de transformação. A troca de posição de uma instância não deve recompilar a receita nem recarregar a malha.

**Aceite** — duas instâncias compartilham o recurso, revisões válidas atualizam ambas, uma revisão inválida mantém os handles antigos funcionais e o acesso a handle vencido retorna erro.

### E02 — ECS, transformação e tempo fixo

**Depende de** — E01.

- [ ] Criar mundo, registro de componentes, spawn e despawn diferidos, IDs persistentes e índice de consultas. Definir política de exclusão de filhos e referências pendentes.
- [ ] Implementar ordenação de transformações, atualização apenas de subárvores alteradas e detecção de ciclos. Cobrir pai com escala não uniforme, espelhamento e conversão local/global.
- [ ] Implementar agendamento da seção 5, RNG com seed, pausa, avanço manual, contadores e digest determinístico.
- [ ] Expor `ronin simulate`, `ronin inspect` e `ronin capabilities --json` com recursos efetivos do momento.

**Aceite** — dez execuções de 3.600 ticks na mesma configuração geram o mesmo digest autoritativo. Um input diferente muda o digest no tick esperado. Nenhum dispositivo gráfico ou de áudio é aberto.

### E03 — Projetos, cenas e prefabs

**Depende de** — E02.

- [ ] Criar manifesto e schemas, gerador `ronin new`, validador `ronin check` e exemplos mínimos da seção 5. Iniciar com projeto vazio e regra Rust de referência.
- [ ] Instanciar prefabs aninhados e variantes com overrides por ID. Permitir duplicar uma instância, reparentear e desfazer. Impedir ciclos e campos desconhecidos em gravações.
- [ ] Montar o pátio em coordenadas métricas. Criar fixtures de porta larga, porta estreita e acesso sem chave. Os dados dos objetos vêm do Forge.
- [ ] Gerar mapa da cena em JSON com posições, limites, referências e origem dos overrides.

**Aceite** — editar o prefab altera o valor herdado, preserva o override de outra instância e não quebra o asset compartilhado. A cena inválida falha antes de modificar o mundo em execução.

### E04 — Física, input e primeira partida sem janela

**Depende de** — E03.

- [ ] Integrar Rapier com corpos fixos, dinâmicos e cinemáticos, camadas, sensores, raycast e varredura de cápsula. Sincronizar visual e corpo por regra explícita de autoridade.
- [ ] Implementar controlador de personagem, gravidade, chão, degraus, encostas e limites de movimento. Testar travessia rápida e contato persistente. A margem lateral usada nas medições deve ser declarada.
- [ ] Mapear ações de movimentação, olhar e interação. Escrever regras mínimas em Rust para chave, porta, baú e altar. Usar animador cinemático provisório orientado pelos parâmetros do asset, depois substituí-lo em E06.
- [ ] Implementar executor mínimo de inputs e asserções. Produzir `locked_gate`, `narrow_gate` e `complete_run`. Congelar a sequência de referência antes da comparação.

**Aceite** — o teste de portão trancado passa, o vão estreito bloqueia e o largo permite a vitória dentro do limite. A partida completa não invoca teleporte, atribuição direta de inventário ou desativação de colisão.

### E05 — Renderer 3D, janela e captura

**Depende de** — E04.

- [ ] Extrair quadro imutável do ECS. Implementar criação e recuperação de dispositivo, redimensionamento, câmera perspectiva e ortográfica, profundidade e descarte de objetos fora da câmera.
- [ ] Desenhar malhas indexadas, instâncias, materiais PBR metallic-roughness básicos, UVs, normal maps, texturas sRGB e lineares, alpha mask, luz direcional e sombra configurável.
- [ ] Implementar `ronin play` em janela e `ronin capture` em textura offscreen. Exportar PNG de cor e mapas de ID e profundidade com metadados da câmera. Fazer readback assíncrono sem travar a simulação a cada quadro.
- [ ] Tratar dispositivos indisponíveis, perda de superfície e resolução mínima. Medir alocações de GPU e reuso de buffers.

**Aceite** — a mesma cena aparece em janela e captura. Um objeto atrás da parede fica oculto no passe de IDs. O validador detecta inversão de orientação na fixture assimétrica. Simulação continua possível sem wgpu.

### E06 — Personagem, clipes e câmera

**Depende de** — E05.

- [ ] Amostrar TRS e morphs, hierarquia de juntas e matrizes inversas nos dados do Forge. Implementar skinning de referência na CPU e comparar com o caminho acelerado quando disponível.
- [ ] Integrar estados idle e caminhada, transições, eventos de clipe e acessórios em juntas. Não aplicar root motion duas vezes. Começar com clipes in-place.
- [ ] Vincular abertura do portão e tampa do baú aos clipes reais. Atualizar colisores cinemáticos de forma coerente com a fase física. Avaliar pose de colisão antes do passo de física e usar o mesmo tempo para apresentação.
- [ ] Adicionar câmera de terceira pessoa com órbita, suavização visual e prevenção de atravessamento de paredes. Manter direção de gameplay derivada do input por tick.
- [ ] Repetir troca do baú aberto em 60%, agora com animação, recursos gráficos e colisores ativos.

**Aceite** — comparar poses de repouso, meio e fim dos clipes com a referência do Forge. O capacete acompanha a cabeça, a tampa pivota corretamente e o herói atravessa a passagem depois da abertura.

### E07 — HUD, áudio, saves e primeira build jogável

**Depende de** — E06.

- [ ] Implementar layout por âncoras, escala de UI, texto, foco, menu inicial, pausa, objetivo ativo, interação e tela final. Expor árvore semântica com IDs e áreas clicáveis para agentes.
- [ ] Criar barramentos de efeitos e interface com volumes independentes, eventos espaciais e backend silencioso. Usar efeitos originais ou assets com licença documentada. Evitar duplicação após pausa e replay.
- [ ] Salvar estado de progressão, relações persistentes e versões dos assets. Migrar versão antiga de teste, detectar gravação incompleta e recuperar a última válida.
- [ ] Integrar inputs reais de teclado e mouse. Mapear ações para gamepad quando suportado. Distribuir um build local de desenvolvimento com caminhos relativos.

**Aceite** — jogar do início ao fim em desktop. Salvar depois de abrir a porta, recarregar e concluir. Repetir sem dispositivo de áudio. Validar HUD em 1280 × 720, 1920 × 1080 e uma janela 4:3.

### E08 — SDK TypeScript e integração de scripts

**Depende de** — E07.

- [ ] Definir contratos para entidades, ações, queries, eventos e comandos. Gerar declarações TypeScript e documentação no mesmo processo que gera schemas. Criar testes de compatibilidade da API pública.
- [ ] Integrar compilação, checagem de tipos, source maps, VM, orçamentos e isolamento descritos na seção 6.1. Testar loop sem fim, erro de importação, sobrecarga e rollback de efeitos.
- [ ] Migrar as regras do Santuário do Ronin para TypeScript. Desativar a implementação Rust equivalente no jogo, mantendo-a como oráculo de teste. Evitar que os dois conjuntos de regras rodem juntos.
- [ ] Implementar atualização de script com migração de estado e retorno à última VM funcional. Instrumentar tempo por sistema e tráfego na fronteira JS/Rust.

**Aceite** — mesma sequência do cenário em Rust e TypeScript gera os mesmos eventos de domínio, flags e inventário, sem exigir igualdade da memória interna das VMs. Alterar um parâmetro de gameplay não recompila a Engine. O player roda sem Node instalado.

### E09 — Autoria de cenas e modelagem dentro da Engine

**Depende de** — E08.

- [ ] Expor `plan`, `apply`, `undo` e `redo` para entidades, prefabs, componentes, parâmetros de receitas e criação de assets. Reusar a fachada do Forge em memória.
- [ ] Implementar revisão esperada e transação conjunta para arquivos de cena, documento do Forge e recursos ativos. Criar recuperação após interrupção entre preparação e confirmação.
- [ ] Permitir criar um asset novo por receita, associar material, gerar colisor, adicionar à cena, alterar uma peça e medir o efeito. Validar de forma independente a alteração local de uma única instância.
- [ ] Criar `ronin forge inspect` e `ronin forge apply` delegando ao mesmo código da fachada. O agente deve acessar todas as operações que o Forge habilita para aquela revisão.

**Aceite** — executar o lote do portão da seção 6.3. Uma edição aceita altera a passagem real. Se falhar a validação de uma segunda ação do lote, nem cena, nem mundo, nem asset persistido ficam parcialmente alterados.

### E10 — CLI estável, sessão persistente e MCP

**Depende de** — E09.

- [ ] Fechar a interface pública da seção 6.3, com ajuda curta, schemas sob demanda e descoberta de capacidades. Incluir guias de uso em português e inglês.
- [ ] Implementar IPC local para a CLI persistente e servidor MCP stdio. Separar sessões, impor raiz autorizada, cotas, limite de resposta, cancelamento, expiração e restrição por capacidade.
- [ ] Cobrir cenários com clientes simultâneos, revisão vencida, requisição duplicada, leitura durante edição, processo morto e reconexão. Escritas inválidas não derrubam o servidor.
- [ ] Gerar configuração de exemplo para Codex com caminho absoluto parametrizável e diretório de trabalho local. Nenhuma alteração global de configuração durante instalação.

**Aceite** — um cliente real negocia MCP, lista ferramentas, consulta a porta, edita, joga, captura evidências e encerra. Repetir o mesmo cenário pela CLI em processos separados com o mesmo resultado semântico.

### E11 — Primeiro jogo criado integralmente por um agente

**Depende de** — E10.

- [ ] Criar o modelo `third-person` com câmera, componentes e SDK genéricos. Manter o modelo `empty` livre de regras da demonstração.
- [ ] Iniciar uma segunda pasta vazia. Entregar ao agente somente a especificação de um minijogo de coleta de três lanternas, a documentação pública, assets básicos autorizados e os comandos instalados.
- [ ] Exigir ao menos um objeto novo modelado pelo agente no Forge, um prefab com instâncias, uma mecânica TypeScript inédita, HUD, vitória, reinício e um teste negativo. Proibir cópia integral do Santuário ou modificação do núcleo para favorecer a demo.
- [ ] Gerar build local preliminar e replay reproduzível. Registrar operações, correções, duração e intervenções humanas. Se for necessário clicar em um editor, abrir questão de automação e fechar a lacuna.

**Aceite** — a partir do requisito em linguagem natural, o agente produz jogo executável com teste completo por input. O verificador pode reproduzir sem acessar IA. Se houve intervenção manual essencial, o fluxo continua parcial até repetir sem essa intervenção.

### E12 — Replay, checkpoints e diagnóstico de divergências

**Depende de** — E11.

- [ ] Implementar formato de replay versionado, hashes de configuração, gravação de inputs, cabeçalho completo, marcadores e digest por intervalo.
- [ ] Implementar pausa, avanço por um tick, `seek`, comparação de duas sessões e busca do primeiro campo divergente. Reexecutar desde o início sempre que um checkpoint não for confiável.
- [ ] Incluir testes atravessando colisões, mudança de cena, timers, animação e execução de script. Comparar retomada com execução contínua durante pelo menos 600 ticks após o ponto restaurado.
- [ ] Permitir que um usuário marque um problema durante uma partida e o Codex recupere contexto anterior, sequência de input, contatos e estado. Salvar somente dados da aplicação necessários à reprodução.

**Aceite** — reproduzir uma falha por comando, recuperar o primeiro tick incorreto e salvar um caso reduzido. Rejeitar replay estrito cuja revisão não corresponda à gravação. Comparação entre revisões exige modo explícito.

### E13 — Observação visual e espacial para agentes

**Depende de** — E12.

- [ ] Implementar vistas do jogador, superior, isométrica e livre com metadados de matriz, resolução, tick e IDs visíveis. Gerar folha de contatos de múltiplos instantes.
- [ ] Produzir relatórios de área visível, alvo encoberto, interseções, HUD fora de tela, objetos fora dos limites e gargalos de passagem. Separar fatos geométricos de heurísticas estéticas.
- [ ] Comparar screenshots em enquadramento fixo com máscara por objeto e tolerâncias calibradas por backend. Armazenar apenas falhas, mudanças relevantes e imagens explicitamente solicitadas.
- [ ] Retornar eventos desde cursor e estado de uma região sem enviar o mundo inteiro. Limitar respostas textuais padrão a 64 KiB com paginação. Nunca incluir imagens ou malhas completas sem solicitação.

**Aceite** — deslocar uma parede para ocultar o baú e detectar a perda de visibilidade por ID. Distinguir alvo oculto de alvo fora do frustum. Corrigir e validar com as mesmas câmeras. Um diagnóstico puramente geométrico deve funcionar sem GPU.

### E14 — QA autônomo e execução em lote

**Depende de** — E13.

- [ ] Implementar testes por seeds, mutação limitada de inputs, invariantes de inventário, ausência de números inválidos, progresso de objetivos e detecção de repetição de estado sem progresso.
- [ ] Definir timeout por cenário, paralelismo limitado por memória, diretórios isolados e ordem estável no resumo. Reproduzir falhas em worker único antes de classificar o resultado.
- [ ] Reduzir sequências removendo blocos de inputs enquanto a mesma asserção falhar. Armazenar caso mínimo encontrado, seed, revisão e diagnóstico. Não prometer o mínimo matemático.
- [ ] Executar o ciclo A/B/C da seção 7 com Codex. Congelar testes, regras, cápsula e inputs. Autorizar apenas mudanças na receita do vão e dados derivados previstos. Revisar diff por caminho e por significado.
- [ ] Simular duas revisões independentes, de material e de gameplay, e uma edição concorrente da mesma porta. Validar combinação segura e rejeição do conflito.

**Aceite** — o agente encontra e corrige o vão estreito, testa novamente e entrega antes/depois, replay e diff. Executar 100 seeds de regressão no perfil de referência. Separar falhas reais, bloqueios suspeitos e derrotas legítimas. Não tratar uma taxa de vitória como prova de diversão.

### E15 — Diagnóstico de performance e execução remota opcional

**Depende de** — E14.

- [ ] Instrumentar tempo por sistema, JS, física, preparação de recursos, CPU e GPU por quadro, esperas, draw calls, triângulos, memória residente e estimativa de recursos gráficos.
- [ ] Medir cenários vazios, jogo completo, centenas de instâncias do baú e alterações frequentes de um asset. Obter baseline antes de otimizar instancing, culling, LOD e processamento paralelo.
- [ ] Produzir `ronin profile` em JSON e sumário legível por humanos. Comparar os mesmos cenários e configurações. Uma execução headless acelerada não mede FPS gráfico.
- [ ] Definir `job.json` com versão, ação permitida, hashes, seed, plataforma, recursos, timeout e artefatos esperados. Provar execução em subprocesso local isolado. Deixar integração real com Cairina Compute opcional, sem criar conexão externa automática.

**Aceite** — relatório reprodutível e identificação do maior gargalo por cenário. O mesmo trabalho local produz asserções equivalentes em processo principal e worker compatível. Erro, timeout ou cancelamento de um worker não apaga evidências dos demais.

### E16 — Empacotamento do jogo e da ferramenta

**Depende de** — E15.

- [ ] Implementar `ronin build` com análise de dependências, compilação de scripts, bake validado, cópia de assets necessários e empacotamento do player. Excluir fontes privadas, históricos, credenciais, cache, MCP e dados de autoria.
- [ ] Gerar pasta distribuível para o host com executável, conteúdo, manifesto, checksums e avisos de licença. Incluir instruções de execução e de remoção. Diferenciar pacote local de instalação assinada ou publicada.
- [ ] Gerar separadamente o kit de desenvolvimento com CLI, MCP, SDK, schemas, exemplos e biblioteca de autoria compatível. Testar instalação e criação de projeto fora do repositório.
- [ ] Inspecionar dependências normais do player e conteúdo final. Mover para uma pasta com espaços e caracteres Unicode, desligar acesso à rede e executar com usuário limpo. Testar erro de recurso ausente e manifesto adulterado.
- [ ] Manter saves fora da pasta do aplicativo. Verificar que atualizar a versão do jogo preserva o save compatível.

**Aceite** — os dois jogos abrem em ambiente desktop limpo, sem Forge, editor, Codex, Rust, Node, Python, configuração de desenvolvedor ou conta. O SDK separado permite reconstruir o jogo a partir dos arquivos de autoria. Apenas plataformas executadas recebem status de verificadas.

### E17 — Candidato a 1.0 e entrega

**Depende de** — E16.

- [ ] Repetir E00 com o contrato atual do Forge, verificar os dois caminhos de consumo e executar a matriz de regressão da seção 9.
- [ ] Repetir o desafio de criação em diretório limpo, do pedido à build, com documentação instalada. Anexar instruções, número de intervenções, casos de teste e evidências.
- [ ] Finalizar guias de cinco minutos para humano e agente, referência da CLI e do SDK, schemas versionados, decisões de arquitetura, limitações, migrações e política de dependências.
- [ ] Gerar relatório de versão com plataformas, comandos, hashes, testes, medições, suportes parciais e falhas conhecidas. Atualizar o cursor e os dois registros de progresso. Não iniciar Studio, serviços externos ou publicações como parte deste plano.

**Aceite** — um agente consegue criar e validar jogos usando a interface pública e o jogador recebe uma build independente. Se apenas o caminho CPU foi verificado, registrar protótipo headless. Se faltarem demonstração por IA ou execução desktop, não marcar o candidato 1.0 como concluído.

## 9. Verificação e operação

### 9.1 Matriz de regressão

| ID | Risco a verificar | Condição de aprovação | Marco |
|---|---|---|---|
| R01 | Saída prematura do Forge | F1–F6 exigidas, cursor repetível e prova vencida rejeitada | E00 |
| R02 | Fonte divergente do pacote | Mesmo recurso por memória e disco, inclusive clipe e dimensões | E00 |
| R03 | Remoção de parte usada | Rejeição sem perda de estado, instâncias ou recursos anteriores | E01 |
| R04 | Simulação acoplada a tempo real | Dez repetições com digest estável no mesmo ambiente | E02 |
| R05 | IDs quebrados após reabertura | Overrides e referências persistem depois de salvar e recarregar | E03 |
| R06 | Vitória por atalho | Porta trancada impede progressão e interação longe do alvo é recusada | E04 |
| R07 | Colisor inconsistente | Cápsula bloqueada em 0,65 m e livre em 0,90 m | E04 |
| R08 | Render silenciosamente ausente | Captura válida com backend e erro tipado quando indisponível | E05 |
| R09 | Deformação incorreta | Três poses e acessórios dentro das tolerâncias do Forge | E06 |
| R10 | Progressão duplicada | Abrir, salvar, recarregar e interagir mantém só um selo | E07 |
| R11 | Script defeituoso | Erro de compilação, loop infinito e migração inválida preservam revisão funcional | E08 |
| R12 | Edição parcial | Falha intermediária restaura cena, asset, bindings e revisão | E09 |
| R13 | Adaptadores divergentes | CLI e MCP produzem o mesmo efeito, erro e diff normalizado | E10 |
| R14 | Ferramentas dependem do editor | Agente constrói o segundo jogo sem edição manual de cena | E11 |
| R15 | Replay inconsistente | Primeiro tick divergente localizado e replay incompatível identificado | E12 |
| R16 | Objetivo invisível | Mapa de ID diferencia oclusão, distância e saída da câmera | E13 |
| R17 | IA mascara regressão | Teste protegido continua válido, diff permitido e jornada corrigida | E14 |
| R18 | Lotes interferem entre si | Seed, limites e evidências preservados após cancelamento de outro trabalho | E15 |
| R19 | Player carrega ferramentas | Árvore, pacote e teste offline comprovam independência | E16 |
| R20 | Dependência da máquina do autor | Fluxo completo repetido em diretório limpo com o kit de desenvolvimento | E17 |

### 9.2 Exemplos de uso pretendido

Os comandos abaixo são especificações de interface a implementar. Testá-los em CI com dados preparados pelo `xtask`. A partir de E10, executar como teste de documentação o subconjunto já entregue. Acrescentar os demais exemplos à medida que os marcos correspondentes passarem. Se a sintaxe real mudar, atualizar o guia, completions e schemas juntos.

```bash
ronin capabilities --json
ronin new prototype --template third-person
ronin example copy shrine --out shrine
cd shrine
ronin check --json
ronin inspect --scene courtyard --entity reward_chest --json
ronin simulate --scenario complete_run --seed 48291 --headless --json
ronin test --scenario locked_gate --json
ronin play --record .ronin/runs/play.replay.json
ronin replay .ronin/runs/play.replay.json --seek 184 --json
ronin capture --scene courtyard --camera player --tick 184 --out .ronin/runs/frame.png
ronin test --suite regression --seeds 100 --headless --json
ronin profile --scenario complete_run --mode desktop --json
ronin build --target host --release --out dist
```

O modelo `third-person` fornece a base genérica em `prototype/`. Implementar `ronin example copy` em E11 para obter uma cópia preparada do Santuário em `shrine/`, com `courtyard`, `reward_chest` e os cenários instalados. Para reproduzir a captura exata de uma falha associar o replay, em vez de avançar a cena sem inputs.

```bash
ronin capture --replay .ronin/runs/play.replay.json --camera player --tick 184 --out .ronin/runs/replay-184.png
ronin forge inspect --asset gate_frame --json
ronin plan --batch tests/fixes/widen-door.json --json
ronin apply --batch tests/fixes/widen-door.json --json
ronin mcp --stdio --root .
```

Gravar pelo menos 185 ticks em `play --record` e criar o diretório de destino automaticamente. O comando MCP fica em primeiro plano. Nos testes iniciá-lo como processo filho, negociar a conexão, encerrar de forma limpa e verificar que não restaram servidores. A correção de porta usa a variante estreita. Obter revisões reais antes de montar o lote, substituindo os IDs ilustrativos da seção 6.

### 9.3 CI e testes locais

Executar do workspace da Engine. Implementar as tarefas junto com o respectivo marco. O job de CPU não pode inicializar janela, áudio ou renderização. Separar testes nativos, integração de ferramentas, testes de GPU, scripts e empacotamento.

```bash
cargo fmt --all -- --check
cargo check --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --locked -p ronin-sim --no-default-features
cargo xtask verify-forge
cargo xtask verify-schemas
cargo xtask test-headless
cargo xtask test-agent
cargo xtask test-replay
cargo xtask test-render
cargo xtask package-smoke
cargo tree --locked -p ronin-player -e normal --no-default-features --features desktop,script
```

| Ambiente | Testes obrigatórios quando disponível | Evidência |
|---|---|---|
| Linux sem display | CPU, scripts, CLI, MCP, dependências, builds locais | Logs, JSON, replays, hashes e uso de memória |
| Linux com Vulkan ou software compatível | Imagens, resize, falhas de superfície, comparação visual | Backend real e referências com tolerâncias |
| macOS arm64 com Metal | Janela, captura, mouse, scripts, integração e pacote | Modelo de dispositivo, medições e instalação local |
| Windows x86_64 | Build nativo, caminhos, locks, backend gráfico disponível e player | Relatório de execução, arquivos e capturas |

Fixar versões de dependências externas no lockfile da ferramenta correspondente. Separar os testes que precisam de agente real dos testes de protocolo sem credenciais. Não solicitar tokens em CI de terceiros para passar a suíte principal. Rodar testes de licença e inventário de dependências antes de qualquer proposta de distribuição pública.

### 9.4 Metas de desempenho e diagnóstico

Os números são alvos iniciais para orientar medições. Não são resultados já alcançados. Produzir um cenário pequeno estável e outro de estresse. Registrar resolução interna, backend, qualidade, energia, build e versão dos assets em todas as execuções.

| Cenário | Meta inicial de referência | Como verificar |
|---|---|---|
| Pátio em 1080p, perfil médio, PC 5700X3D + RTX 2060 | Orçamento de 16,67 ms por quadro a 60 Hz | Medir p50, p95, p99 de tempos de quadro e CPU/GPU com apresentação documentada |
| Pátio em 1280 × 720, MacBook Air M4 | Mesmo alvo inicial com perfil ajustável | Relatar resolução efetiva e sustentação após aquecimento |
| Regressão sem GPU | Processar mais rápido que tempo real no cenário pequeno | Dividir segundos simulados por tempo real e relatar ticks por segundo |
| Edição de transformação | Zero recompilações de malhas e zero decodificações novas de texturas | Contadores em teste automatizado |
| Interação por agente | Respostas pequenas por padrão e imagens sob demanda | Medir bytes, chamadas, latência e proporção de respostas paginadas |

Rodar em release, aquecer por 30 segundos e medir pelo menos três janelas de 60 segundos para renderização. Comparar revisões no mesmo equipamento. Para tarefas curtas, executar ao menos 20 repetições após aquecimento. Investigar aumento reproduzível superior a 20% de tempo ou memória. Se p95 ultrapassar o orçamento gráfico, isolar CPU, GPU e espera antes de reduzir qualidade. Arquivar o cenário e o relatório. Não transformar medianas isoladas em alegações comerciais.

### 9.5 Conteúdo de cada entrega

```text
.ronin/evidence/<marco>/<run-id>/
  summary.json
  commands.log
  environment.json
  assertions.json
  asset-diff.json
  replay.json
  captures/
  metrics.json
```

Incluir apenas os artefatos pertinentes ao marco e marcar ausências. Usar caminhos relativos, remover segredos e dados pessoais dos logs, limitar retenção e preservar a última falha mínima reproduzível. O registro em Markdown do projeto aponta para evidência suficiente para reconstrução, inclusive quando arquivos grandes forem descartados.

**Para cada retomada**, registrar marco, tarefa, commit ou hash do conteúdo verificado, alterações locais existentes, comandos, último teste, causa da falha, hipóteses já descartadas e próxima ação. Não vincular a continuidade à disponibilidade de uma conversa, ao nome de um agente ou a memória de contexto.

## 10. Referências primárias e decisões futuras

Consultar a documentação compatível com a versão efetivamente instalada. A seleção de bibliotecas é um ponto de partida. Caso uma alternativa seja necessária, registrar o teste que motivou a troca e repetir as verificações de contrato.

| Referência | Aplicação |
|---|---|
| [Khronos — glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html) | Espaços, matrizes, animação, skins, materiais e GLB |
| [Cargo — features](https://doc.rust-lang.org/cargo/reference/features.html) | Isolamento de dependências de autoria e runtime |
| [Bevy ECS](https://docs.rs/bevy_ecs/latest/bevy_ecs/) | Mundo, queries e agendamento |
| [Rapier — determinismo](https://rapier.rs/docs/user_guides/rust/determinism/) | Limites e requisitos para reprodutibilidade |
| [wgpu](https://wgpu.rs/) e [winit](https://docs.rs/winit/latest/winit/application/trait.ApplicationHandler.html) | Renderer e ciclo de vida da aplicação |
| [Kira](https://docs.rs/kira/latest/kira/) | Áudio e separação por backend |
| [TypeScript — noEmit](https://www.typescriptlang.org/tsconfig/noEmit.html) e [esbuild — tipos de conteúdo](https://esbuild.github.io/content-types/) | Checagem de tipos e geração de JavaScript |
| [rquickjs — Runtime](https://docs.rs/rquickjs/latest/rquickjs/struct.Runtime.html) | VM, memória e interrupção de scripts |
| [SDK oficial de MCP em Rust](https://github.com/modelcontextprotocol/rust-sdk) | Servidor, transportes e testes de cliente |

**Entrega final ao mantenedor** — apresentar os dois jogos, os caminhos para as builds, a sequência reproduzível de criação por agente, os relatórios de preservação do Forge e os limites restantes. Destacar o que exigiu intervenção humana e o que foi testado de fato. Registrar Studio, Android, Web e orquestração distribuída como propostas posteriores, sem iniciar novos projetos automaticamente.
