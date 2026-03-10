***

# 🚀 AI Coder - Advanced AI IDE (Open-Source Cursor Alternative)

Yeh project ek high-performance, open-source AI IDE (VS Code Extension) hai jo Cursor aur GitHub Copilot jaisi advanced capabilities provide karta hai. Iska core engine Rust mein likha gaya hai, jo DeepSeek API aur RAG (Retrieval-Augmented Generation) ka use karke 100% accurate code aur hardware (EDA/KiCad) designs generate karta hai. 

Is project ka sabse bada feature iska **"Smart Context Engine"** hai, jo 128K context window ko efficiently pack karta hai taki AI kabhi hallucinate na kare aur "Lost in the Middle" problem ka shikar na ho.

## ✨ Key Features

*   🧠 **Illusion of Infinite Context:** DeepSeek API ke sath Smart Token Budgeting (System + Editor State + Chat + Retrieved Context) ka use karke AI ko exact wahi code diya jata hai jo zaroori hai.
*   🌳 **Semantic AST Parsing:** Code ko line-by-line todne ke bajaye, Tree-sitter ka use karke ise semantically (Functions, Structs, Classes) mein chunk kiya jata hai.
*   🔍 **Hybrid Search (RRF):** PostgreSQL mein pgvector (Semantic meaning) aur BM25 (Exact keyword/variable match) dono ko combine karke Reciprocal Rank Fusion (RRF) ke through absolute best code chunks nikalta hai.
*   🤖 **Agentic Tools & ReAct Loop:** AI sirf chat nahi karta, balki khud se `read_file`, `edit_file`, `search_codebase`, aur `run_terminal_command` jaise tools use karke autonomous actions le sakta hai.
*   ⚡ **Lightning Fast FIM (Fill-In-the-Middle):** Redis aur active context ka use karke 100-200ms ki latency ke sath real-time "Ghost Text" autocomplete suggestions.
*   🔌 **Hardware/EDA Support:** Normal code ke sath-sath `.kicad_sch` aur `.kicad_pcb` formats ko samajhne aur edit karne ki special shamta.

## 🛠️ Tech Stack

*   **Frontend / UI:** VS Code Extension API, TypeScript, React/Vite (Webview Sidebar).
*   **Backend:** Rust (Axum Framework, Tokio) - Heavy traffic aur millisecond processing ke liye.
*   **Databases:** 
    *   **PostgreSQL + pgvector:** Long-term memory aur Vector Embeddings (BGE-m3) store karne ke liye.
    *   **Redis:** Short-term memory, Chat history (TTL cache), aur Rate Limiting ke liye.
*   **LLM Engine:** DeepSeek V3 / Coder API.

## 🏗️ Architecture (The 5 Phases)

Yeh project 5 core phases mein divided hai:
1.  **Infrastructure & Storage:** Postgres aur Redis connection pools aur schema setup.
2.  **Code Ingestion Engine:** Background worker jo Git ignore ko respect karte hue files scan karta hai aur Tree-sitter + SHA-256 hash checking se embeddings banata hai.
3.  **The "Eyes" (VS Code Plugin):** Active tab, cursor position, aur terminal errors ko track karke Rust backend ko bhejta hai.
4.  **Context Packer:** Token limit (e.g., 80,000 safe tokens) ko dhyan mein rakhte hue highest priority information filter karna.
5.  **Agentic Execution:** SSE (Server-Sent Events) ke through code stream karna aur UI mein Red/Green Diff Decorators dikhana.

## 🚀 Getting Started (Local Development)

Is project ko locally test karne ke liye neeche diye gaye steps follow karein:

### Prerequisites
*   [Docker](https://www.docker.com/) (Database ke liye)
*   [Rust & Cargo](https://www.rust-lang.org/)
*   [Node.js & npm](https://nodejs.org/)
*   DeepSeek API Key

### Step 1: Start Database Services
PostgreSQL (pgvector ke sath) aur Redis ko background mein chalayein:
```bash
# Start PostgreSQL with pgvector
docker run --name cursor-clone-db -e POSTGRES_PASSWORD=supersecret -e POSTGRES_DB=ai_coder -p 5432:5432 -d pgvector/pgvector:pg16
```
*(Reference:)*

### Step 2: Run the Rust Backend
Apne backend folder `ai-coder-backend` mein jayein aur server start karein:
```bash
cd ai-coder-backend
# Make sure .env has your database and API keys
cargo run
```
Backend `localhost:3000` par start ho jayega.

### Step 3: Launch VS Code Extension in Debug Mode
1. Ek nayi VS Code window mein apna Extension folder open karein.
2. Dependencies install karein: `npm install`.
3. Keyboard par **F5** press karein (ya Run > Start Debugging par click karein).
4. Ek nayi `[Extension Development Host]` window open hogi jahan aapka plugin active hoga! Kisi bhi test project folder ko open karein aur AI sidebar se chat shuru karein.

## 🤝 Contributing
Contributions are welcome! Aap naye Agentic Tools add karne, Tree-sitter parsers ko improve karne, ya UI/UX enhance karne ke liye Pull Requests bhej sakte hain.

## 📄 License
This project is licensed under the MIT License.

***
