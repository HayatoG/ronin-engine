# Seu primeiro jogo em cinco minutos

Você vai criar uma cena em terceira pessoa, testar uma caminhada e abrir uma versão que funciona fora do SDK. Para só jogar, abra a pasta `Santuario` ou `Lanternas` da entrega e execute `./ronin-player` no Terminal. Mantenha a pasta `Content` ao lado do executável.

## 1. Prepare o Terminal

No macOS com Apple Silicon, abra o Terminal na pasta `RoninSDK` já extraída. A criação do projeto usa Node instalado na máquina. O kit traz TypeScript, esbuild e o Forge. Os comandos abaixo valem para a sessão atual.

```sh
export RONIN_SDK="$PWD"
export PATH="$RONIN_SDK/bin:$PATH"
unset RONIN_TS_TOOLS
node --version
ronin --version
ronin capabilities --json
```

Confira se a resposta traz `ok` igual a `true` e se `result.templates` inclui `third-person`. Caso o Terminal não encontre `ronin`, confira se `"$RONIN_SDK/bin/ronin"` existe. Se faltar Node, prepare-o antes da autoria. O jogo pronto dispensa Node.

## 2. Crie um projeto novo

Use uma pasta gravável fora do SDK. Se `prototype` já existir, escolha outro nome nos dois últimos comandos.

```sh
mkdir -p "$HOME/Jogos Ronin"
cd "$HOME/Jogos Ronin"
ronin new prototype --template third-person --json
cd prototype
```

A cena fica em `scenes/main.scene.json`. O personagem já tem animação, câmera e controles. Para mudar o título da janela, acrescente `title = "Minha jornada"` na seção `[project]` de `ronin.toml`. As regras do jogo ficam em `src/main.ts`.

## 3. Confira a primeira caminhada

```sh
ronin check --json
ronin inspect --scene main --entity player --json
ronin test --scenario walk --headless --json
```

O personagem anda em frente durante 60 ticks e para. O teste termina no tick 65. Confira `result.final.tick` igual a 65 e `result.final.grounded` igual a `true`. A cena inicial permite explorar o jardim sem condição de vitória. Se aparecer um erro do TypeScript, corrija o primeiro arquivo e linha em `diagnostics` e repita `check`.

## 4. Jogue e gere uma cópia independente

```sh
ronin play
```

Pressione Enter para iniciar. Use WASD e o mouse. Esc abre a pausa, E interage quando houver um alvo e R reinicia. Feche a janela para voltar ao Terminal. Se a máquina estiver sem saída de áudio, experimente `ronin play --silent`.

```sh
ronin build --target host --release --out dist --json
./dist/ronin-player
```

O modelo já reservou `dist` vazia. Para a próxima compilação, escolha uma nova pasta, por exemplo `--out ../prototype-v2`. Leve a pasta do jogo inteira. O arquivo `LEIA-ME.txt` indica onde ficam os saves. A entrega local ainda requer revisão de licenças e assinatura antes de distribuição pública.

Para acrescentar um objeto, um objetivo e um teste próprio, siga [Do projeto vazio à primeira partida](making-games.md). Para recriar um dos jogos da entrega, consulte [Instalação e exemplos](kit.md). A [referência da CLI](cli.md) explica como comparar imagens, gravar partidas e recuperar um erro.
