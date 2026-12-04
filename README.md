# SAM Manager — Modern Steam Utility Suite

Uma reimaginação moderna, minimalista e completa do clássico *Steam Achievement Manager*, construída com **C# (.NET)** e **Steamworks.NET**. O projeto reúne gerenciamento de conquistas, farm automatizado de horas em segundo plano e limpeza instantânea de atividade recente em uma única interface desktop.

![License](https://img.shields.io/badge/license-MIT-84cc16?style=flat-square)
![Platform](https://img.shields.io/badge/platform-Windows-18181b?style=flat-square)
![Steamworks](https://img.shields.io/badge/API-Steamworks.NET-18181b?style=flat-square)

---

## ✨ Funcionalidades

### 📚 Biblioteca & Sincronização
* **Detecção Automática:** Identifica automaticamente a conta Steam ativa e o diretório de instalação (`C:\Program Files (x86)\Steam`).
* **Busca e Ordenação:** Filtre rapidamente sua biblioteca por nome ou ordene por jogos recentes, exibindo tempo total de jogo e progresso de conquistas.

### 🏆 Gerenciador de Conquistas
* **Controle Granular:** Visualize todas as conquistas de um título com descrição e porcentagem global de raridade.
* **Ações em Lote ou Individuais:** Alterne conquistas individualmente por meio de chaves rápidas ou utilize a opção **Desbloquear todas** e confirme com **Aplicar alterações**.

### ⏱️ Farm de Horas (Idler)
* **Execução em Segundo Plano:** Acumule tempo de jogo sem precisar manter o jogo pesado aberto ou instalado.
* **Controle de Sessão e Limites:** Defina metas personalizadas por sessão (ex.: `2 horas`) e um teto máximo diário (ex.: `8 horas`) com cronômetro em tempo real.
* **Modo Seguro:** Pausa automaticamente o farm caso você inicie o jogo real na Steam, evitando conflitos de sessão.

### 🧹 Limpar Atividade Recente
* **Remoção sem Rastros:** Limpa os 3 jogos exibidos na aba *"Atividade Recente"* do seu perfil público da Steam sem afetar suas horas jogadas, conquistas ou dados da conta.
* **Orquestração Multi-Processo:** Inicia simultaneamente três sessões ocultas (`AppIDs 635240, 635241, 635242`) que sobrescrevem o histórico recente e encerram de forma limpa logo em seguida.

---

## 📸 Screenshots

| Biblioteca & Conquistas | Farm de Horas |
| :---: | :---: |
| ![Biblioteca e Conquistas](./docs/screenshots/biblioteca.png) | ![Farm de Horas](./docs/screenshots/farm.png) |

| Limpar Atividade | Preferências |
| :---: | :---: |
| ![Limpar Atividade](./docs/screenshots/limpar-atividade.png) | ![Preferências](./docs/screenshots/preferencias.png) |

*(Nota: crie uma pasta `docs/screenshots/` no repositório e salve as capturas de tela com esses nomes para exibi-las automaticamente).*

---

## 🚀 Como Usar

### Pré-requisitos
* **Windows 10 / 11**
* Cliente da **Steam** aberto e conectado à sua conta
* **.NET Runtime** (conforme versão configurada no projeto)

### Instalação e Execução
1. Baixe a última versão compilada na aba [**Releases**](../../releases) ou clone o repositório:
   ```bash
   git clone [https://github.com/wn0t/SAM-Manager.git](https://github.com/wn0t/SAM-Manager.git)