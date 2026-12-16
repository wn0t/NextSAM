# NextSAM — Suíte Moderna e Multiplataforma de Utilitários para Steam (Windows & Android)

🌐 **Idioma:** [English](./README-english.md) | **Português (Brasil)**

Uma reescrita arquitetural completa em **Rust** e evolução visual/funcional inspirada no clássico **Steam Achievement Manager (SAM)** de [gibbed](https://github.com/gibbed/SteamAchievementManager). Alimentado por um **core compartilhado em Rust (`crates/core`)** de alta performance, o **NextSAM** roda nativamente tanto no **Windows (Desktop)** quanto no **Android (APK)** com consumo mínimo de memória e bateria, reunindo gerenciamento de conquistas, **farm de horas multi-jogos (até 32 títulos simultâneos)**, **farm inteligente de cartas**, **controle de status (Online / Invisível / Offline)**, **alternador rápido de contas Steam**, **limpador de atividade recente em um clique** e uma **interface inspirada na Apple com dois temas (OLED Dark & Clean Light)**.

![Licença](https://img.shields.io/badge/licença-Zlib-0A84FF?style=flat-square)
![Feito em Rust](https://img.shields.io/badge/feito_em-Rust-DEA584?style=flat-square&logo=rust)
![Plataformas](https://img.shields.io/badge/plataformas-Windows%20%7C%20Android-18181B?style=flat-square)
![Inspirado Em](https://img.shields.io/badge/inspirado_em-gibbed%2FSAM%20%26%20UpdogFarmer-18181B?style=flat-square)

---

## 🔥 Matriz de Paridade de Recursos (PC vs. Android APK)

Reconstruído do zero em **Rust** com um motor de protocolo compartilhado (`crates/core`), o **NextSAM** leva os recursos do desktop para o celular respeitando as particularidades de cada plataforma:

| Recurso | SAM Clássico | Desktop (Windows) | Android (APK) | Observação Técnica |
| :--- | :---: | :---: | :---: | :--- |
| **Farm de Cartas (Auto Inteligente / Solo / `<2h`)** | ❌ | ✅ | ✅ | Mesmo motor em `crates/core`; no Android usa `CMsgClientGamesPlayed` via WebSocket CM |
| **Hour Booster (até 32 jogos simultâneos)** | ❌ | ✅ | ✅ | Via 1 pacote `CMsgClientGamesPlayed` no Android (zero processos filhos, consumo mínimo de bateria) |
| **Status Online / Invisível / Offline** | ❌ | ✅ | ✅ | No Android via `CMsgClientChangeStatus` direto no CM (`EPersonaState`) |
| **Modo Seguro (pausa se jogar em outro PC)** | ❌ | ✅ | ✅ | No Android via `ClientPlayingSessionState` / `LoggedInElsewhere` com retomada em backoff |
| **Login QR Code + Credenciais / Steam Guard** | ❌ | ✅ | ✅ | Suporta login por usuário/senha + Steam Guard e leitura de QR Code |
| **Multi-Contas (Troca Rápida)** | ❌ | ✅ *(`loginusers.vdf`)* | ✅ *(Keystore AES-GCM)* | Lista de sessões/refresh tokens salvos no dispositivo; troca com 1 toque |
| **Gerenciador de Conquistas (SAM)** | ✅ | ✅ *(Desbloquear / Bloquear)* | 👁️ *Somente leitura / Oculto* | Escrita de conquistas depende da `steamclient.dll` local no Windows (a Valve bloqueia escrita via Web API) |
| **Limpar Atividade Recente** | ❌ | ✅ | ✅ | Envia AppIDs `635240`, `635241`, `635242` por `4s` via `CMsgClientGamesPlayed` |
| **Segundo Plano (`ForegroundService` + `WakeLock`)** | — | — | ✅ | Serviço `specialUse` com notificação persistente (jogos ativos, cartas restantes, timer + botões Pausar/Parar) |

---

## ✨ Principais Recursos

### 🦀 Arquitetura Compartilhada em Rust (`crates/core`)
* **Rápido e Ultraleve:** Escrito 100% em Rust com rede assíncrona (`tokio`), enviando pacotes Protobuf leves direto nos servidores CM da Steam sem abrir processos filhos pesados.
* **Experiência Unificada:** Tanto o executável do Windows quanto o APK do Android compartilham a mesma lógica central e a interface moderna nos temas **OLED Dark** e **Clean Light**.

### ⏱️ Farm de Horas Inteligente Multi-Jogos (Até 32 Jogos)
* **Idling Paralelo:** Selecione até **32 jogos** da sua biblioteca para farmar horas simultaneamente em segundo plano — sem precisar baixar ou abrir os jogos no PC, e rodando via um único pacote `CMsgClientGamesPlayed` no Android.
* **Metas de Sessão e Limites Diários:** Defina metas personalizadas por sessão (ex.: `2 horas`) e limites máximos diários (ex.: `8 horas`) acompanhados por um cronômetro em tempo real.
* **Proteção Modo Seguro:** Monitora `ClientPlayingSessionState` / `LoggedInElsewhere` para pausar o farm na hora caso você abra um jogo em outro dispositivo, retomando automaticamente com *backoff* ao encerrar.

### 🃏 Farm Inteligente de Cartas *(Auto Inteligente / Solo / `<2h`)*
* **Modos Flexíveis de Drop:** Prioriza automaticamente jogos com cartas restantes usando as estratégias **Auto Inteligente**, **Solo** ou **limite `<2h`**.
* **Controle de Status na Steam:** Alterne sua visibilidade entre **Online**, **Invisível** ou **Offline** (`CMsgClientChangeStatus`) diretamente pelo app enquanto farma.

### 🧹 Limpador de Atividade Recente em Um Clique *(Windows & Android)*
* **Limpeza da Vitrine do Perfil:** Remove os 3 jogos exibidos na seção *"Atividade recente"* do seu perfil público da Steam sem alterar o tempo total de jogo, conquistas desbloqueadas ou status da conta.
* **Sobrescrita em 4 Segundos:** Simula temporariamente os AppIDs `635240`, `635241` e `635242` por 4 segundos via `CMsgClientGamesPlayed` para limpar o histórico recente de forma instantânea.

### 🔄 Alternador Rápido de Contas & Cofre Seguro de Tokens
* **No Windows:** Lê as contas locais do `loginusers.vdf`, atualiza o Registro do Windows (`AutoLoginUser`), reinicia a Steam sem pedir senha ou código e cria atalhos `.lnk` personalizados na Área de Trabalho com o avatar de cada conta (`NextSAM.exe --switch <NomeDaConta>`).
* **No Android:** Armazena múltiplas sessões e *refresh tokens* criptografados via **Android Keystore (AES-GCM)**, permitindo trocar de conta com 1 toque e autenticar via **QR Code** ou **Credenciais + Steam Guard**.

### 🏆 Gerenciador de Conquistas & Sincronização
* **Leitura e Escrita Completa no Windows:** Navegue pelas conquistas com porcentagem global de raridade, alterne individualmente ou use **Unlock All** + **Apply Changes** via integração local com o Steamworks.
* **UX Transparente no Android:** Como a Valve restringe a modificação de conquistas à `steamclient.dll` local no Windows (bloqueando escrita via Web API), o editor é ocultado graciosamente no Android para evitar falsas promessas.

### 📱 Execução em Segundo Plano no Android
* **Estabilidade Máxima:** Roda como um `ForegroundService` (`specialUse`) com `WakeLock` e solicitação amigável para ignorar otimização de bateria.
* **Notificação Persistente Interativa:** Exibe os jogos ativos, cartas restantes e timer da sessão em tempo real, com botões rápidos para **Pausar** ou **Parar** o farm.

### 🎨 Sistema Duplo de Temas (OLED Dark & Clean Light)
* **Preto OLED Puro (`#000000`):** Projetado para alto contraste e economia de bateria em telas AMOLED e monitores desktop, com bordas finas e tipografia inspirada na Apple.
* **Clean Light (`#F5F5F7`):** Modo claro limpo estilo macOS/iOS, alternável a qualquer momento pelo app.

---

## 📸 Capturas de Tela

| Biblioteca e Farm Multi-Jogos | Alternador de Contas e Atalhos |
| :---: | :---: |
| ![Biblioteca e Idler](./screenshots/library.png) | ![Alternador de Contas](./screenshots/accounts.png) |

| Limpador de Atividade Recente | Temas OLED Dark / Clean Light |
| :---: | :---: |
| ![Limpador de Atividade Recente](./screenshots/clear-activity.png) | ![Temas e Preferências](./screenshots/preferences.png) |

---

## 🙏 Créditos e Agradecimentos

* **Inspiração Original:** Inspirado no [**SteamAchievementManager**](https://github.com/gibbed/SteamAchievementManager) criado por **Rick ([@gibbed](https://github.com/gibbed))** para gerenciamento de conquistas no desktop, e no [**UpdogFarmer**](https://github.com/LossyDragon/UpdogFarmer) criado por **[@LossyDragon](https://github.com/LossyDragon)** para os conceitos de farm de cartas e horas em segundo plano no Android.
* **NextSAM (Reescrita em Rust & Versão Mobile):** Arquitetura completa em Rust, motor compartilhado `crates/core`, redesign de UI/UX, farm de horas multi-jogos, limpador de atividade recente e alternador multi-contas desenvolvidos por **[@wn0t](https://github.com/wn0t)**.

---

## ⚠️ Aviso Legal

Este software é um utilitário independente de código aberto fornecido para fins educacionais e de gerenciamento pessoal de conta. O **NextSAM** não é afiliado nem endossado pela Valve Corporation ou pela Steam. Use com responsabilidade e evite executar ferramentas de terceiros enquanto estiver jogando títulos protegidos por sistemas anti-cheat ativos (como o VAC).

---

## 📦 Download e Compilação (Build)

### Binários Prontos para Uso (Recomendado)
Pacotes pré-compilados para **Windows (`.zip` / `.exe`)** e **Android (`.apk`)** estão disponíveis diretamente na aba [**Releases**](../../releases):
1. Acesse [**Releases**](../../releases) e baixe a versão mais recente para sua plataforma:
   * **Windows:** Baixe o `NextSAM-windows-x64.zip`, extraia os arquivos, certifique-se de que o **Cliente Steam** esteja aberto e execute o `NextSAM.exe`.
   * **Android:** Baixe o `NextSAM-android.apk`, instale no aparelho, faça login via **QR Code** ou **Steam Guard** e aceite a exceção de otimização de bateria para manter o farm ativo em segundo plano.

### Compilando a partir do Código-Fonte (Workspace Rust)

1. **Pré-requisitos:**
   * **Toolchain Rust** (`rustup`, `cargo` stable)
   * **Para Windows Desktop:** Windows 10/11 + MSVC Build Tools
   * **Para Android APK:** Android SDK, Android NDK, `cargo-ndk` e targets Android no Rust (`aarch64-linux-android`, `armv7-linux-androideabi`)

2. **Clonar o Repositório:**
   ```bash
   git clone https://github.com/wn0t/NextSAM.git
   cd NextSAM
   ```

3. **Compilar para Windows (Release):**
   ```bash
   cargo build --release
   ```

4. **Compilar Core Nativo e APK Android:**
   ```bash
   # Compila o core compartilhado em Rust para as arquiteturas Android
   cargo ndk -t arm64-v8a -t armeabi-v7a -o ./android/app/src/main/jniLibs build --release

   # Gera o APK Android via Gradle
   cd android
   ./gradlew assembleRelease
   ```
