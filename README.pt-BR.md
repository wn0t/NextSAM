# NextSAM — Suíte Moderna e Completa de Utilitários para Steam

🌐 **Idioma:** [English](./README.md) | **Português (Brasil)**

Um fork de nova geração e uma evolução visual e funcional completa do clássico **Steam Achievement Manager (SAM)** criado por [gibbed](https://github.com/gibbed/SteamAchievementManager). Desenvolvido em **C# (.NET)** sobre a base do `NextSAM.API` / Steamworks, o **NextSAM** combina o gerenciamento de conquistas com um **farm de horas em segundo plano para até 32 jogos simultâneos**, um **alternador rápido de contas Steam com atalhos personalizados na área de trabalho**, um **limpador de atividade recente em um clique** e uma **interface inspirada na Apple com dois temas (OLED Dark & Clean Light)**.

![Licença](https://img.shields.io/badge/licença-Zlib-0A84FF?style=flat-square)
![Plataforma](https://img.shields.io/badge/plataforma-Windows-18181B?style=flat-square)
![Fork](https://img.shields.io/badge/fork_de-gibbed%2FSteamAchievementManager-18181B?style=flat-square)

---

## 🔥 NextSAM vs. Steam Achievement Manager Clássico

Enquanto o *Steam Achievement Manager* original foca apenas em desbloquear ou bloquear conquistas e estatísticas por meio de uma interface WinForms antiga, o **NextSAM** expande o código original (`NextSAM.API`, `NextSAM.Game`, `NextSAM.Picker`) para uma suíte completa de utilitários para desktop:

| Recurso | SAM Clássico | NextSAM |
| :--- | :---: | :---: |
| **Desbloquear / Bloquear Conquistas e Ações em Massa** | ✅ | ✅ |
| **Interface Moderna (Temas OLED Dark & Clean Light)** | ❌ | ✅ |
| **Farm de Horas Multi-Jogos (Até 32 Jogos Simultâneos)** | ❌ | ✅ |
| **Metas de Sessão, Limites Diários e Pausa Automática (Safe Mode)** | ❌ | ✅ |
| **Alternador Rápido de Contas Steam (Troca Local sem Senha)** | ❌ | ✅ |
| **Atalhos na Área de Trabalho com Avatar (`.lnk` + CLI `--switch`)** | ❌ | ✅ |
| **Limpador de Atividade Recente em Um Clique (Multi-Processos)** | ❌ | ✅ |
| **Detecção Automática da Conta Steam e Diretório de Instalação** | ❌ | ✅ |

---

## ✨ Principais Recursos

### 🔄 Alternador Rápido de Contas & Atalhos na Área de Trabalho *(Novo)*
* **Troca Instantânea de Conta:** Lê as contas locais salvas no `loginusers.vdf`, atualiza o Registro do Windows (`AutoLoginUser`) e reinicia a Steam automaticamente sem exigir senha ou código do Steam Guard para sessões já conectadas.
* **Atalhos Personalizados com Avatar:** Cria um atalho `.lnk` diretamente na sua Área de Trabalho usando o avatar em cache da conta convertido para `.ico`, permitindo alternar de conta com um único clique via linha de comando (`NextSAM.exe --switch <NomeDaConta>`).

### ⏱️ Farm de Horas Inteligente Multi-Jogos (Até 32 Jogos)
* **Idling Paralelo:** Selecione até **32 jogos** da sua biblioteca para farmar horas simultaneamente em segundo plano com consumo quase nulo de recursos — sem precisar abrir ou sequer ter os jogos instalados.
* **Metas de Sessão e Limites Diários:** Defina metas personalizadas por sessão (ex.: `2 horas`) e limites máximos diários (ex.: `8 horas`) acompanhados por um cronômetro em tempo real.
* **Proteção Safe Mode:** Detecta automaticamente quando você inicia um jogo real na Steam e pausa o farm em segundo plano na hora para evitar conflitos de sessão.

### 🧹 Limpador de Atividade Recente em Um Clique
* **Limpeza da Vitrine do Perfil:** Remove os 3 jogos exibidos na seção *"Atividade recente"* do seu perfil público da Steam sem alterar o tempo total de jogo, conquistas desbloqueadas ou status da conta.
* **Orquestração Multi-Processos:** Inicia três sessões ocultas isoladas (`AppIDs 635240, 635241, 635242`) simultaneamente para sobrescrever o histórico recente e as encerra de forma limpa segundos depois.

### 🎨 Sistema Duplo de Temas (OLED Dark & Clean Light)
* **Preto OLED Puro (`#000000`):** Projetado para setups com alto contraste e baixo cansaço visual, com bordas finas e tipografia inspirada no macOS.
* **Clean Light (`#F5F5F7`):** Modo claro limpo estilo macOS, alternável a qualquer momento pelo rodapé da barra lateral.

### 🏆 Gerenciador Moderno de Conquistas & Sincronização
* **Controle Individual ou em Massa:** Navegue pelas conquistas com descrições e porcentagem global de raridade, alterne uma a uma ou use **Unlock All** + **Apply Changes**.
* **Detecção Automática e Busca Rápida:** Detecta automaticamente seu perfil ativo da Steam e o diretório de instalação (`C:\Program Files (x86)\Steam`), com filtro e ordenação instantâneos da biblioteca.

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

* **Projeto Original:** Este repositório é um fork do [**SteamAchievementManager**](https://github.com/gibbed/SteamAchievementManager) criado por **Rick ([@gibbed](https://github.com/gibbed))**. Toda a base de integração com o Steamworks (`NextSAM.API`, originalmente `SAM.API`) deve sua existência ao seu trabalho pioneiro.
* **NextSAM:** Redesign de interface (UI/UX), farm de horas multi-jogos, limpador de atividade recente e alternador de contas desenvolvidos por **[@wn0t](https://github.com/wn0t)**.

---

## ⚠️ Aviso Legal

Este software é um utilitário independente de código aberto fornecido para fins educacionais e de gerenciamento pessoal de conta. O **NextSAM** não é afiliado nem endossado pela Valve Corporation ou pela Steam. Use com responsabilidade e evite executar ferramentas de terceiros baseadas no Steamworks enquanto estiver jogando títulos protegidos por sistemas anti-cheat ativos (como o VAC).

---

## 📦 Download e Compilação (Build)

### Versão Pronta para Uso (Recomendado)
Se você não quiser compilar o projeto manualmente, pacotes `.zip` prontos estão disponíveis diretamente na aba [**Releases**](../../releases):
1. Acesse [**Releases**](../../releases) e baixe o arquivo `NextSAM-vX.X.X.zip` mais recente.
2. Extraia todos os arquivos para uma pasta dedicada (mantenha a `NextSAM.API.dll` e todas as dependências juntas).
3. Certifique-se de que o **Cliente Steam** esteja aberto e conectado na sua conta, e execute o `NextSAM.exe`.

### Compilando a partir do Código-Fonte
Para compilar o **NextSAM** manualmente no Windows:

1. **Pré-requisitos:**
   * **Windows 10 / 11**
   * **.NET SDK / Visual Studio 2022** (com a carga de trabalho *Desenvolvimento para desktop com .NET* instalada)
   * **Git**

2. **Clonar e Compilar via Terminal:**
   ```bash
   git clone [https://github.com/wn0t/NextSAM.git](https://github.com/wn0t/NextSAM.git)
   cd NextSAM
   dotnet restore NextSAM.sln
   dotnet build NextSAM.sln -c Release
