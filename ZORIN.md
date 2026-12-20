# RustyFiles 1.3.1-beta.1 para Zorin OS

Versão experimental das fases 1 e 2. O ZIP contém o código-fonte e mantém o desenho da interface GPUI. O diálogo externo «Abrir com» usa GTK 3 por meio de Python GI. O gestor de ficheiros continua em Rust. Não há alteração automática do gestor predefinido.

## Primeiro arranque

Na pasta que contém Cargo.toml, em Zorin OS x86_64, usa uma conta normal com Rust instalado pelo rustup. É preciso acesso à Internet para o Cargo obter dependências do GitHub e do crates.io. A versão de mail-parser fixada no Cargo.lock requer Rust 1.98 ou posterior.

```bash
bash scripts/zorin.sh setup
bash scripts/zorin.sh run
```

O primeiro comando instala dependências com apt e actualiza o Rust estável. O segundo compila os dois programas com o perfil fast e inicia o RustyFiles. Se o computador tiver pouca memória, usa `CARGO_BUILD_JOBS=1 bash scripts/zorin.sh run`. A primeira compilação pode demorar. Os executáveis ficam em `target/fast/rustyfiles` e `target/fast/directlook`.

O modo run cria uma nova pasta em target/zorin-teste.* para as preferências, os dados XDG, a lixeira da aplicação e os exemplos. A janela continua a ter acesso aos teus ficheiros e à área de transferência do sistema. Não é uma sandbox. Não uses dados importantes nem actives a associação como gestor predefinido durante o teste. A lixeira deste modo de ensaio é separada da do Nautilus. A pasta do ensaio fica disponível depois de fechar.

## Verificação

- `bash scripts/zorin.sh check` verifica os dois programas sem criar executáveis.
- `bash scripts/zorin.sh test` corre o teste de integração com comandos simulados e a bateria de testes Linux. Os testes de comunicação local requerem sockets Unix.
- `bash scripts/zorin.sh build` compila sem abrir a aplicação.
- O registo acumulado fica em `target/zorin.log`. Revê caminhos pessoais antes de o partilhares.

## Ensaio no ambiente gráfico

1. Abre Origem. Faz duplo clique em «Olá mundo.txt» e confirma a abertura no editor predefinido. Experimenta também «Abrir com».
2. Copia o ficheiro para Destino. Escolhe manter ambos e confirma que os conteúdos são diferentes. Repete com Cancelar.
3. Usa F2 para mudar o nome para «Relatório 01.txt». Experimenta um nome já ocupado e confirma que o ficheiro existente fica intacto.
4. Corta o ficheiro renomeado e cola em Origem. Confirma que chegou e que saiu de Destino.
5. Envia o ficheiro para a lixeira do RustyFiles e restaura-o. Testa a eliminação permanente apenas numa cópia descartável.
6. Testa copiar entre Nautilus e RustyFiles nos dois sentidos. Usa `echo "$XDG_SESSION_TYPE"` para identificar a sessão. O caminho Wayland usa wl-clipboard e o X11 usa xclip.

## Limites desta entrega

A interacção real com o ambiente gráfico e a interoperabilidade com o Nautilus precisam de validação local. O menu Colar pode ficar activo sem uma selecção válida. A indicação de corte pode permanecer até à próxima operação se outra aplicação mudar a área de transferência. O leitor aceita listas de URI locais e o formato GNOME. A escrita de ficheiros usa o formato GNOME. O suporte a volumes externos usa a lixeira da pasta pessoal. A substituição de um ficheiro por uma pasta ou vice-versa é recusada para proteger o destino. As opções avançadas de Windows e as transferências remotas ficam fora destas duas fases.

## Fix 04 · GNOME Shell 46 e Wayland

Na pasta do projecto executa `bash scripts/glass.sh install` e `bash scripts/zorin.sh build`.
Termina a sessão e volta a entrar para o GNOME reconhecer a extensão local.
Executa `bash scripts/glass.sh enable` e `bash scripts/zorin.sh run`.
Escolhe HyperGlass ou Acrílico. Move uma janela com vídeo atrás do gestor. A extensão recebe o PID e o raio via D-Bus e acrescenta uma camada com Shell.BlurMode.BACKGROUND por baixo da superfície. O controlador verifica periodicamente se a extensão está disponível. O fundo permanece sólido sem confirmação. Não se usa papel de parede nem captura do ecrã. A opacidade da janela inteira não é modificada.

Para desactivar usa `bash scripts/glass.sh disable`. Para remover usa `bash scripts/glass.sh remove`. A extensão corre no GNOME Shell da conta actual. O script não requer sudo. Para diagnóstico usa `gnome-extensions info rustyfiles-glass@local` e `journalctl -b /usr/bin/gnome-shell | grep -i rustyfiles`.

## Gerar pacotes no Zorin amd64

```bash
sudo apt install dpkg-dev binutils curl ca-certificates desktop-file-utils squashfs-tools python3
bash scripts/package-zorin.sh
```

O script pede ao Cargo uma compilação incremental antes de empacotar os dois executáveis de target/fast e compara os binários byte a byte na preparação. Para gerar apenas um formato, acrescenta `deb` ou `appimage` ao comando de empacotamento. O directório dist recebe os pacotes e os ficheiros SHA-256. A primeira geração do AppImage requer acesso ao GitHub para obter o appimagetool e o runtime do AppImage. Para renovar a cache, muda o nome da pasta rustyfiles/packaging dentro de XDG_CACHE_HOME (por omissão ~/.cache).

O AppImage destina-se ao Zorin com as bibliotecas do ambiente de compilação. Usa o Vulkan, o GTK, o Python GI, o GIO e os utilitários da sessão instalados no sistema. O pacote Debian calcula dependências dos binários com dpkg-shlibdeps. Ambos usam as preferências normais da conta e a lixeira do sistema, fora da pasta temporária usada pelo modo de ensaio. Nenhum instala automaticamente a extensão ou altera o gestor predefinido por comando.

### Instalação opcional do vidro numa conta nova com GNOME 46

Se o vidro já funciona, não é necessário alterar nada. Com o .deb instalado, usa `bash /usr/share/rustyfiles/scripts/glass.sh install`. Com o AppImage, usa `./dist/RustyFiles-1.3.1-beta.1-x86_64.AppImage --rustyfiles-glass install`. Termina a sessão, volta a entrar e repete o comando escolhido substituindo install por enable. A extensão é por utilizador e continua instalada depois de remover os pacotes. Para a remover, usa remove em vez de enable antes de apagar a aplicação.

## Fix 06 · Arrastar ficheiros no Wayland

Actualiza os executáveis com `bash scripts/zorin.sh build` antes de gerar os pacotes. Para experimentar, usa `bash scripts/zorin.sh run`. Abre Origem num separador e Destino noutro. Arrasta pelo nome ou ícone e larga no separador Destino. Dentro do RustyFiles, Ctrl pede uma cópia e Shift pede uma deslocação. Sem modificadores, o primeiro ficheiro e o destino no mesmo dispositivo indicam uma deslocação. Usa ficheiros descartáveis no primeiro ensaio. Confirma também a selecção por rectângulo no espaço vazio.

Ao sair da janela, o GPUI oferece os caminhos locais via Wayland. A aplicação receptora decide se aceita os ficheiros. A saída não confirma a transferência. Os membros virtuais de arquivos e o arrasto com o botão direito ficam de fora desta alteração. Para consultar os eventos do último ensaio, usa `grep -F '[Drag]' target/zorin.log | tail -20`.


## Fix 08 — Empacotamento e instâncias

Base: fix06 original, com os nomes de ficheiros Unicode preservados. O código de arrastar e de desfoque mantém-se. A comparação com fix07 encontrou apenas dois scripts alterados e quatro nomes de ficheiros de teste mal codificados. A causa efectiva do arrasto ainda precisa de validação no Zorin. No Linux a bandeja ainda é uma função vazia, pelo que o processo ficava invisível se o modo de execução em segundo plano estivesse ligado (por omissão ligado). Agora, fechar a última janela termina o processo quando estiverem concluídas as transferências. Não se eliminam preferências.

Os executáveis são iguais nos pacotes e na pasta target/fast. Os lançadores registam o hash SHA-256, o tipo de sessão e o modo de configuração. O DEB instala /usr/bin/rustyfiles-launch, usado pelo menu de aplicações, mas preserva /usr/bin/rustyfiles. AppImage e script de origem usam o mesmo lançador.

- `bash scripts/launch-zorin.sh --rustyfiles-quit` solicita a saída da instância principal antiga (sem matar o processo).
- `bash scripts/zorin.sh run` abre uma instância isolada para ensaio.
- `bash scripts/zorin.sh run-normal` abre a aplicação com as preferências persistentes.
- `./dist/RustyFiles-1.3.1-beta.1-zorin4-x86_64.AppImage --rustyfiles-test` abre o AppImage com o mesmo ambiente isolado de run. A opção também funciona com rustyfiles-launch instalado pelo DEB.
- `./dist/RustyFiles-1.3.1-beta.1-zorin4-x86_64.AppImage --rustyfiles-build-info` imprime o hash do executável interno sem abrir a aplicação.

O AppImage normal continua a usar as preferências persistentes. O modo de ensaio não deve ser usado para gerir ficheiros importantes.

## Fix 09 — Gestor de ficheiros predefinido no Zorin

A opção regista o ficheiro .desktop com um caminho permanente (AppImage ou DEB) e usa GIO/xdg-mime para associar inode/directory. Verifica se a associação foi aceite, actualiza o interruptor e guarda o gestor anterior para repor ao desactivar. Se o modo de teste estiver em uso, abre a aplicação normalmente antes de activar a associação: o ambiente isolado usa uma pasta XDG de dados temporária. Para confirmar usa `gio mime inode/directory` e `xdg-open "$HOME"`. A associação de pastas não substitui automaticamente o serviço D-Bus FileManager1 nem os atalhos personalizados do GNOME.

## Fix 10 — Estado do gestor predefinido

Usa Gio.AppInfo.get_default_for_type para ler a associação actual do ambiente gráfico, sem interpretar texto traduzido. Reconhece também um desktop ID alternativo que aponta ao executável ou AppImage em execução. Actualiza o estado para o Home e Settings a cada quatro segundos e redesenha as entidades das janelas imediatamente depois dos cliques. Mantém a associação existente; não volta a registar o gestor automaticamente.


## Fix 11 — Activação do gestor de ficheiros

A opção em Home e Definições usa a mesma rotina e apresenta no próprio RustyFiles quaisquer erros. Regista um lançador permanente e usa directamente Gio.DesktopAppInfo.set_as_default_for_type para inode/directory, com alternativas gio e xdg-mime. Confirma o resultado em novo processo e, se necessário, corrige uma preferência de pastas específica do ambiente que já exista na conta. Não modifica outros tipos MIME nem ficheiros do sistema.

O modo de ensaio de scripts/zorin.sh run e --rustyfiles-test continua isolado: abre normalmente o AppImage ou DEB, ou usa scripts/zorin.sh run-normal, para alterar a preferência real. O AppImage não deve estar em /tmp. O gestor anterior é guardado para reposição. O serviço D-Bus FileManager1 e atalhos personalizados são independentes desta associação.

Pacotes: RustyFiles-1.3.1-beta.1-zorin7-x86_64.AppImage e rustyfiles_1.3.1~beta.1-1zorin7_amd64.deb. Não é necessário apagar target nem reinstalar a extensão de desfoque.


## Fix 12 — Associação XDG/GIO e FileManager1

O diagnóstico no Zorin mostrou GIO em RustyFiles, XDG em Nautilus, e o serviço FileManager1 detido por Nautilus. A entrada de menu criada pelo Portix mantém-se intacta. Uma entrada dedicada com ID com.rustyfiles.linux.folder-handler.desktop evita aspas desnecessárias em Exec e a activação verifica tanto GIO como XDG. O serviço de sessão FileManager1 é instalado apenas por pedido do utilizador, utiliza Python GI e encaminha ShowFolders e ShowItems (com --select) para o lançador permanente. Não termina Nautilus: se este não permitir a substituição do nome D-Bus, fica em espera até o nome ser libertado. Desactivar remove apenas a entrada de serviço do RustyFiles e repõe a associação anterior. Não substitui caixas de diálogo GTK/Qt/portais nem implementa ShowItemProperties remoto. Não altera o Portix, o blur ou o drag-and-drop.

Pacotes: RustyFiles-1.3.1-beta.1-zorin8-x86_64.AppImage e rustyfiles_1.3.1~beta.1-1zorin8_amd64.deb.


## Fix 13 — Invalidar cache de fontes alteradas

O ZIP anterior preservou datas antigas de ficheiros editados. Ao extrair por cima de um projecto já compilado, Cargo podia reutilizar rf-linux antigo enquanto recompilava rf-app, provocando E0425 (bridge_status inexistente). O script source-freshness.py compara SHA-256 das fontes locais e actualiza apenas a data de ficheiros alterados; no primeiro uso actualiza as fontes modificadas durante o porte. Não apaga target nem as dependências compiladas. Os ficheiros alterados desta entrega também têm a data actualizada no ZIP.

A integração de pastas e FileManager1 é a da Fix 12. Pacotes: RustyFiles-1.3.1-beta.1-zorin9-x86_64.AppImage e rustyfiles_1.3.1~beta.1-1zorin9_amd64.deb.


## Fix 14 — Selector de ficheiros Wayland (experimental)

Implementa um backend próprio do XDG Desktop Portal, limitado à interface FileChooser, com OpenFile, SaveFile, escolha de pastas e selecção múltipla de ficheiros. Usa o picker RustyFiles existente com o mesmo protocolo JSON e socket Unix privado por pedido. Cada janela de selecção corre numa instância isolada, com cópia das preferências, sem alterar a configuração da janela principal. Pedidos SaveFiles, opções personalizadas ou filtros incompatíveis são encaminhados para o backend GTK/GNOME anterior, quando disponível. O portal devolve URI local e o próprio xdg-desktop-portal mantém o controlo das permissões de aplicações em sandbox.

O DEB instala o descritor no directório reconhecido pelo portal. Para AppImage, instalar uma única vez a partir da raiz do projecto:
`sudo install -Dm644 packaging/linux/rustyfiles.portal /usr/share/xdg-desktop-portal/portals/rustyfiles.portal`
O descritor não activa o serviço nem altera preferências por si só. Depois activa “Abrir / Guardar” na configuração rápida ou Definições; termina a sessão e reabre o navegador. Ao desactivar, repõe a preferência anterior; termina a sessão para recarregar. Não remove outros backends nem reinicia o portal automaticamente, evitando interromper partilha de ecrã e outras sessões. A integração não altera o selector interno de aplicações que não usam o portal; o vínculo modal com a janela Wayland de origem não está implementado nesta fase. Nenhuma compilação ou teste realizado nesta entrega.

Pacotes: RustyFiles-1.3.1-beta.1-zorin10-x86_64.AppImage e rustyfiles_1.3.1~beta.1-1zorin10_amd64.deb.

### fix15 — Wayland: arrastar para outras aplicações e diagnosticar o selector

O GPUI fixado no Cargo.toml só promove um arrasto externo com um MouseMove
fora da viewport. No Wayland isso pode chegar tarde ou nunca chegar. O
RustyFiles antecipa esta promoção nos últimos 20 pixels lógicos da janela,
apenas para arrastos de ficheiros locais com o botão esquerdo pressionado.
O evento interno de GPUI não injeta input no compositor. O protocolo de
arrasto nativo do GPUI oferece text/uri-list. Os arrastos internos fora da
margem continuam a usar o comportamento anterior. É necessária validação
no Zorin com o compositor real.

A configuração do selector consulta o ambiente do serviço do portal, e a
activação verifica a interface D-Bus antes de escolher o backend. Desactiva
e volta a activar a opção na versão nova e termina a sessão. Para diagnóstico:
bash scripts/diagnose-wayland.sh. Aplicações que usem selectores próprios
ou directamente GTK/Qt, sem o portal, não são redireccionadas por esta integração.

Não foram compilados nem executados testes para fix15.

### fix16 — Diagnóstico de 20/12/2026

O log confirmou que o XDG Desktop Portal selecciona RustyFiles e que a
activação D-Bus funciona. O processo lançado não se ligava ao socket no
prazo. A nova versão estabelece a ligação antes de preparar GPUI e os
serviços de fundo. O selector isolado abre a janela após preparação dos
globais e termina quando a última janela fecha. O backend regista cada
etapa e aplica um limite de 35 segundos à criação da janela após conectar
(não ao tempo de escolha do utilizador). Continua a existir fallback GTK/GNOME.

O log do drag mostrava o início do arrasto local, sem promoção nem chamada
wl_data_device.start_drag. Para Wayland nativo, o RustyFiles solicita a
promoção no próprio início do gesto de arrastar, através da API pública
dispatch_event do GPUI fixado. O GPUI pode restaurar a carga local ao entrar
na janela de origem. Não é input sintético enviado ao compositor. Os
modificadores em arrastos internos e o comportamento entre janelas devem
ser validados; RUSTYFILES_WAYLAND_LEGACY_DND=1 permite voltar ao comportamento
anterior temporariamente. Não altera o backend X11.

A nova revisão é -zorin12. Actualiza explicitamente o AppImage instalado
no Portix e confirma o hash interno com --rustyfiles-build-info. Com a
preferência activada, executa bash scripts/refresh-filechooser.sh e termina
a sessão, para que não fique o Python do backend anterior em memória.
Sem compilação ou testes executados nesta entrega.

### fix17 — activar o selector real no Linux

A compilação fix16 revelou a causa anterior do selector não ligar:
lib.rs importava linux_stubs::picker, cujo begin() só chamava cx.quit(),
enquanto picker.rs estava condicionado a Windows. A fix17 remove esse
stub e compila a implementação verdadeira nas duas plataformas. Os
recursos Win32 (ownership de HWND, UI Automation, Snap To e promoção de
janela) ficam condicionados a Windows; a comunicação Unix e o selector
de ficheiros/pastas continuam no código comum. Mantém as alterações
de drag-and-drop da fix16. A revisão dos pacotes é -zorin13.
Ainda é necessário compilar e validar no Zorin; nenhum teste foi executado.

### fix18 — distribuição sem comandos de terminal para o utilizador final

1. Instalar o DEB pela interface gráfica ou abrir o AppImage a partir de
   uma localização permanente (por exemplo, instalado pelo Portix).
2. Activar «Abrir / Guardar» na configuração rápida ou nas Definições.
3. Se o descritor do sistema ainda não existir (AppImage), o RustyFiles
   pede autorização gráfica do Polkit apenas para escrever o descritor
   fixo do portal. Cancelar deixa a associação anterior intacta.
   O DEB já inclui esse descritor e não precisa desse passo.
4. Escolher «Aplicar agora» ou «Mais tarde». Só com consentimento é
   reiniciado o serviço xdg-desktop-portal, pois isso pode interromper
   partilhas de ecrã e pedidos de outras aplicações. Alternativamente,
   terminar a sessão e entrar aplica a preferência.
5. Desactivar o interruptor repõe a preferência anterior.

O arranque normal actualiza o backend e o caminho persistente apenas se
a integração já pertence ao RustyFiles. Não há prompts administrativos
ao arrancar nem reactivação de uma opção desactivada. O backend novo
consulta o caminho a cada pedido e reinicia-se quando estiver ocioso
após uma actualização; uma migração de versões antigas pode necessitar
de terminar a sessão uma vez, sem comandos de terminal.
O script refresh-filechooser.sh continua disponível apenas para diagnóstico.
Apps que não usam o XDG Desktop Portal continuam com os seus próprios
selectores. Para AppImage, caso a distribuição não disponha de Python GI
ou do agente gráfico Polkit, usar a instalação gráfica do DEB.
A revisão de pacotes é -zorin14. Verificação estática apenas: sem compilar
ou testar funcionalmente a aplicação.

### fix19 — indicação visual do arrasto externo (Wayland)

O backend GPUI iniciava o arrasto nativo sem superfície de ícone. Agora
fornece uma superfície Wayland própria com ícone genérico de ficheiro/pasta
(ou documentos sobrepostos numa seleção múltipla). O compositor posiciona-a
junto ao ponteiro; a transferência URI, as ações e a seleção de ficheiros
existentes do fix18 não foram alteradas. Se não for possível criar o buffer
SHM, o arrasto continua sem ícone.

A revisão de pacotes é -zorin15. Inclui a mesma revisão do rf-gpui localmente
em vendor/rf-gpui; não modifica a cache Git do Cargo. A cache target é
preservada, mas os crates GPUI podem ser recompilados uma vez por mudarem
de origem. Não foi compilado nem testado nesta entrega.

### fix20 — miniatura e ícone reais durante o arrasto externo

O arrasto nativo Wayland passa a apresentar o mesmo RenderImage (primeiro
frame) que a linha ou mosaico do RustyFiles já desenha, inclusive Fotos e
Recentes do Início. O gesto usa a representação do item pressionado, mesmo
quando a seleção inclui vários ficheiros. O bitmap é reduzido ou ampliado
proporcionalmente para caber em 64 px, preservando a transparência. A seleção
múltipla mantém uma segunda cópia deslocada. Se a imagem ainda estiver a
carregar, usa o símbolo da categoria do próprio RustyFiles; o ícone genérico
do fix19 é apenas a última alternativa se nenhuma imagem estiver disponível.
Não é feita nova leitura/descodificação do ficheiro arrastado. O payload
text/uri-list, ações, serial, duração e cancelamento do arrasto mantêm-se.

A revisão dos pacotes é -zorin16. Sem dependências novas nem alterações
ao Cargo.lock. Mantém o target, os materiais e o selector predefinido do
fix19. Não foi compilado nem executado/testado nesta entrega.

### fix21 — Guardar / Guardar como pelo selector do RustyFiles

O backend deixava pedidos com choices, SaveFiles e determinados filtros
fora do picker. O fix21 transmite as opções personalizadas do XDG FileChooser,
mostra-as com os componentes do RustyFiles e devolve os seus IDs/valores.
Normaliza globs comuns com classes de letras, consulta a base MIME local
e, em SaveFile, mantém a janela RustyFiles mesmo quando não existe uma
conversão exacta de filtro (mostra todos os ficheiros, conserva o filtro
original para o portal). Abre numa pasta real se não receber uma válida,
conserva o nome sugerido e a confirmação antes de substituir. SaveFiles
selecciona uma pasta e propõe destinos distintos sem criar nem sobrescrever
ficheiros. A criação efectiva continua a cargo da aplicação solicitante.
O diagnóstico identifica o método e a quantidade de filtros e opções;
não regista o nome do ficheiro.

A revisão de pacotes é -zorin17. O arranque normal actualiza automaticamente
o backend se já estiver activado. Pode ser necessário fechar e voltar a
abrir os programas que pedem o diálogo, ou terminar sessão uma vez se o
backend antigo ainda estiver activo. Aplicações que chamam GTK/Qt ou um
selector próprio directamente (sem FileChooser do portal) não são
interceptadas. Sem compilar nem testar a aplicação.
