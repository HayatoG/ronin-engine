# Exportação exata de GLB

Para preservar uma importação sem edição, mantenha o diretório inteiro do projeto. O documento `.forge.json` contém a revisão, o caminho relativo da fonte armazenada e o respectivo hash BLAKE3. Uma cópia com a política `exact` também preserva extensões opacas, sem atestar a conformidade dessas extensões.

Os exemplos geram os próprios dados em uma pasta temporária nova. Importam o herói, movem a pasta inteira do projeto para um nome com acento e espaços, mudam o caminho do GLB original e verificam a cópia exportada. Guardam os arquivos para inspeção e imprimem a localização no terminal.

Para Bash, execute na raiz do Forge.

```bash
bash examples/exact/roundtrip.sh
```

Para PowerShell 7, execute na mesma raiz.

```powershell
pwsh -File ./examples/exact/roundtrip.ps1
```

## Uso com o binário instalado

Crie a pasta do projeto e use nomes de saída novos. Escolha um GLB local autocontido.

```sh
mkdir projeto
ronin-forge import hero.glb --out projeto/hero.forge.json --json
ronin-forge export projeto/hero.forge.json --policy exact --out copia.glb --json
```

Se o destino existir, a CLI sai com código 5 e preserva os dados. Em caso de fonte ausente ou divergente, restaure a cópia de segurança que corresponde ao hash do documento antes de exportar novamente. Abra documentos de versões futuras com uma ferramenta compatível.

O teste de processo `cargo test --locked -p ronin-cli --test exact` cobre esses casos, uma extensão desconhecida e dois processos que disputam o mesmo arquivo com fontes diferentes. O arquivo publicado deve conter integralmente os bytes da única operação bem-sucedida.
