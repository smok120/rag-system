<script>
  import { onMount } from 'svelte';
  import Icon from '$lib/icons.svelte';

  let tab = 'chat';
  let health = null;
  let system = null;
  let docs = [];
  let templates = [];
  let selectedTemplate = null;
  let draft = {};
  let generatedUrl = '';
  let token = '';
  let error = '';
  let statusMsg = '';

  // chat
  let messages = []; // {role: 'user'|'assistant', text, sources}
  let query = '';
  let busy = false;
  let transcriptEl = null;

  // ветка чатов: история сохраняется в localStorage
  let chats = []; // {id, title, messages, updated}
  let activeChatId = null;
  const CHATS_KEY = 'rag-chats';

  function loadChats() {
    try {
      chats = JSON.parse(localStorage.getItem(CHATS_KEY) || '[]');
    } catch {
      chats = [];
    }
  }

  function saveChats() {
    localStorage.setItem(CHATS_KEY, JSON.stringify(chats));
  }

  function persistActiveChat() {
    if (!activeChatId) return;
    const snap = messages.map((m) => ({ ...m, pending: false }));
    chats = chats.map((c) => (c.id === activeChatId ? { ...c, messages: snap, updated: Date.now() } : c));
    saveChats();
  }

  function dedupeSources(results) {
    // один файл — одна карточка (лучший фрагмент); два разных файла — обе
    const byFile = new Map();
    for (const r of results || []) {
      const cur = byFile.get(r.file);
      if (!cur || (r.score ?? 0) > (cur.score ?? 0)) byFile.set(r.file, r);
    }
    return [...byFile.values()].sort((a, b) => (b.score ?? 0) - (a.score ?? 0));
  }

  // docs
  let uploadFile = null;
  let fileInput = null;
  let statusFilter = 'all';

  // settings
  let form = {
    llm: { temperature: 0.2, max_tokens: 512, n_ctx: 4096, n_threads: 0 },
    search: { top_k: 5, bm25_weight: 0.45, dense_weight: 0.55 }
  };

  const NAV = [
    { id: 'chat', label: 'Чат', icon: 'chat' },
    { id: 'docs', label: 'База знаний', icon: 'book' },
    { id: 'templates', label: 'Шаблоны', icon: 'file' },
    { id: 'settings', label: 'Настройки', icon: 'sliders' },
    { id: 'system', label: 'Система', icon: 'cpu' }
  ];

  const isJson = (opts) => opts.method && opts.method !== 'GET';

  async function api(path, opts = {}) {
    const headers = { ...(opts.headers || {}) };
    if (isJson(opts)) headers['Content-Type'] = 'application/json';
    if (isJson(opts)) headers['X-CSRF-Token'] = token;
    const res = await fetch(path, { ...opts, headers });
    if (!res.ok) throw new Error(await res.text());
    return res.json();
  }

  async function loadAll() {
    try {
      health = await api('/api/health');
      token = health.csrf_token || token;
      system = await api('/api/system');
      const settings = await api('/api/settings');
      form = {
        llm: {
          temperature: settings.llm?.temperature ?? 0.2,
          max_tokens: settings.llm?.max_tokens ?? 512,
          n_ctx: settings.llm?.n_ctx ?? 4096,
          n_threads: settings.llm?.n_threads ?? 0
        },
        search: {
          top_k: settings.search?.top_k ?? 5,
          bm25_weight: settings.search?.bm25_weight ?? 0.45,
          dense_weight: settings.search?.dense_weight ?? 0.55
        }
      };
      const d = await api('/api/documents');
      docs = d.documents || [];
      const t = await api('/api/templates');
      templates = t.templates || [];
      if (templates.length > 0 && !selectedTemplate) selectTemplate(templates[0]);
      error = '';
    } catch (e) {
      error = e.message;
    }
  }

  onMount(() => {
    loadChats();
    loadAll();
  });

  function scrollDown() {
    if (transcriptEl) transcriptEl.scrollTop = transcriptEl.scrollHeight;
  }

  $: if (busy || messages.length) setTimeout(scrollDown, 30);

  function modeLabel(mode) {
    return mode === 'gpu' ? 'GPU (Vulkan)' : mode === 'cpu' ? 'CPU' : 'Авто';
  }

  async function ask() {
    const q = query.trim();
    if (!q || busy) return;
    busy = true;
    error = '';
    query = '';
    // если активного чата нет — создаём ветку
    if (!activeChatId) {
      activeChatId = `c${Date.now()}`;
      chats = [{ id: activeChatId, title: q.slice(0, 48), messages: [], updated: Date.now() }, ...chats];
    } else {
      const c = chats.find((x) => x.id === activeChatId);
      if (c && !c.messages.length) c.title = q.slice(0, 48);
    }
    messages = [...messages, { role: 'user', text: q, sources: [] }];
    messages = [...messages, { role: 'assistant', text: '', sources: [], pending: true }];

    try {
      const res = await fetch('/api/chat', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'X-CSRF-Token': token },
        body: JSON.stringify({ query: q, limit: 5 })
      });
      if (!res.ok) throw new Error(await res.text());

      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let buffer = '';
      let acc = '';
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        let idx;
        while ((idx = buffer.indexOf('\n\n')) !== -1) {
          const block = buffer.slice(0, idx);
          buffer = buffer.slice(idx + 2);
          for (const line of block.split('\n')) {
            if (line.startsWith('data: ')) {
              const data = line.slice(6);
              if (data !== '[DONE]') acc += data;
            }
          }
        }
        messages = messages.map((m, i) =>
          i === messages.length - 1 ? { ...m, text: acc } : m
        );
      }
      // источники: отдельный поиск, дедупликация по файлу
      const search = await api('/api/search', {
        method: 'POST',
        body: JSON.stringify({ query: q, limit: 5 })
      });
      messages = messages.map((m, i) =>
        i === messages.length - 1 ? { ...m, sources: dedupeSources(search.results) } : m
      );
    } catch (e) {
      error = e.message;
      messages = messages.map((m, i) =>
        i === messages.length - 1 ? { ...m, text: m.text || `Ошибка: ${e.message}` } : m
      );
    } finally {
      busy = false;
      messages = messages.map((m) => ({ ...m, pending: false }));
      persistActiveChat();
      await loadAll();
    }
  }

  function newChat() {
    if (busy) return;
    activeChatId = null;
    messages = [];
    query = '';
  }

  function openChat(id) {
    if (busy || id === activeChatId) return;
    const c = chats.find((x) => x.id === id);
    if (!c) return;
    activeChatId = id;
    messages = c.messages.map((m) => ({ ...m, pending: false }));
  }

  function deleteChat(id) {
    if (busy || !confirm('Удалить этот чат?')) return;
    chats = chats.filter((c) => c.id !== id);
    saveChats();
    if (activeChatId === id) {
      activeChatId = null;
      messages = [];
    }
  }

  function chatTime(ts) {
    try {
      return new Date(ts).toLocaleString('ru-RU', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
    } catch {
      return '';
    }
  }

  async function upload() {
    if (!uploadFile) return;
    statusMsg = '';
    error = '';
    try {
      const dataUrl = await new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result);
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(uploadFile);
      });
      await api('/api/documents/upload', {
        method: 'POST',
        body: JSON.stringify({ filename: uploadFile.name, content_base64: dataUrl.split(',')[1] })
      });
      statusMsg = `Файл ${uploadFile.name} добавлен`;
      uploadFile = null;
      if (fileInput) fileInput.value = '';
      await loadAll();
    } catch (e) {
      error = e.message;
    }
  }

  function handleDrop(event) {
    event.preventDefault();
    uploadFile = event.dataTransfer.files?.[0] || null;
  }

  function selectTemplate(template) {
    selectedTemplate = template;
    generatedUrl = '';
    const next = {};
    for (const field of template.fields || []) next[field.name] = '';
    draft = next;
  }

  async function generateDoc() {
    if (!selectedTemplate) return;
    statusMsg = 'Генерация DOCX…';
    error = '';
    try {
      const result = await api('/api/generate', {
        method: 'POST',
        body: JSON.stringify({ template: selectedTemplate.template, fields: draft })
      });
      generatedUrl = result.download_url;
      statusMsg = 'DOCX сгенерирован';
    } catch (e) {
      statusMsg = '';
      error = e.message;
    }
  }

  async function removeDoc(file) {
    if (!confirm(`Удалить ${file} из индекса?`)) return;
    try {
      await api('/api/documents/delete', { method: 'POST', body: JSON.stringify({ file }) });
      statusMsg = `Файл ${file} удалён`;
      await loadAll();
    } catch (e) {
      error = e.message;
    }
  }

  async function reindex(rebuild = false) {
    statusMsg = 'Индексация…';
    error = '';
    try {
      await api('/api/index', { method: 'POST', body: JSON.stringify({ rebuild }) });
      statusMsg = rebuild ? 'Индекс пересобран' : 'Индексация проверена';
      await loadAll();
    } catch (e) {
      statusMsg = '';
      error = e.message;
    }
  }

  async function setMode(mode) {
    statusMsg = `Переключение на ${modeLabel(mode)}…`;
    error = '';
    try {
      await api('/api/settings/llm/mode', { method: 'POST', body: JSON.stringify({ mode }) });
      statusMsg = `Режим ${modeLabel(mode)} включён`;
      await loadAll();
    } catch (e) {
      statusMsg = '';
      error = e.message;
    }
  }

  async function saveSettings() {
    statusMsg = 'Сохранение…';
    error = '';
    try {
      await api('/api/settings', {
        method: 'PUT',
        body: JSON.stringify({
          llm: {
            temperature: Number(form.llm.temperature),
            max_tokens: Number(form.llm.max_tokens),
            n_ctx: Number(form.llm.n_ctx),
            n_threads: Number(form.llm.n_threads)
          },
          search: {
            top_k: Number(form.search.top_k),
            bm25_weight: Number(form.search.bm25_weight),
            dense_weight: Number(form.search.dense_weight)
          }
        })
      });
      statusMsg = 'Настройки сохранены';
      await loadAll();
    } catch (e) {
      statusMsg = '';
      error = e.message;
    }
  }

  async function detect() {
    statusMsg = 'Перепроверка железа…';
    error = '';
    try {
      system = await api('/api/system/detect', { method: 'POST' });
      statusMsg = 'Данные обновлены';
    } catch (e) {
      statusMsg = '';
      error = e.message;
    }
  }

  function fmtSize(size) {
    if (!size) return '—';
    if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} КБ`;
    return `${(size / 1024 / 1024).toFixed(1)} МБ`;
  }

  function typeIcon(type) {
    if (type === 'pdf') return 'file';
    if (type === 'docx') return 'file';
    return 'file';
  }

  $: filteredDocs = docs.filter((d) => statusFilter === 'all' || d.status === statusFilter);
  $: currentMode = health?.mode || system?.runtime?.mode || 'auto';
</script>

<div class="shell">
  <aside class="sidebar">
    <div class="logo">
      <div class="logo-mark"><Icon name="chat" /></div>
      <div class="logo-text">
        <b>RAG</b>
        <span>локальная база документов</span>
      </div>
    </div>

    <nav class="nav">
      {#each NAV as item}
        <button class="nav-item" class:active={tab === item.id} on:click={() => (tab = item.id)}>
          <Icon name={item.icon} />
          <span>{item.label}</span>
        </button>
      {/each}
    </nav>

    <div class="chats-block">
      <div class="chats-head">
        <span>Чаты</span>
        <button class="chat-new" on:click={newChat} title="Новый чат"><Icon name="plus" /></button>
      </div>
      {#if chats.length === 0}
        <p class="chats-empty">История пуста</p>
      {:else}
        <div class="chats-list">
          {#each chats as c (c.id)}
            <div class="chat-item" class:active={c.id === activeChatId}>
              <button class="chat-open" on:click={() => openChat(c.id)}>
                <span class="chat-title">{c.title}</span>
                <span class="chat-time">{chatTime(c.updated)}</span>
              </button>
              <button class="chat-del" on:click={() => deleteChat(c.id)} title="Удалить чат"><Icon name="trash" /></button>
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <div class="sidebar-footer">
      <div class="status-line" title="LLM: {health?.llm?.loaded ? 'загружен' : 'не загружен'}">
        <span class="dot" class:on={health?.llm?.loaded}></span>
        LLM {health?.llm?.model || ''}
      </div>
      <div class="status-line"><Icon name="cpu" /> {modeLabel(currentMode)}</div>
    </div>
  </aside>

  <main class="main">
    {#if error}<div class="alert error"><Icon name="alert" /> {error}</div>{/if}
    {#if statusMsg}<div class="alert ok">{statusMsg}</div>{/if}

    {#if tab === 'chat'}
      <section class="page chat-page">
        <header class="page-head">
          <div>
            <h1>Чат</h1>
            <p class="muted">Вопросы по базе документов — с цитатами источников</p>
          </div>
          <button class="btn ghost" on:click={newChat}><Icon name="plus" /> Новый чат</button>
        </header>

        <div class="transcript" bind:this={transcriptEl}>
          {#if messages.length === 0}
            <div class="empty">
              <div class="empty-icon"><Icon name="chat" /></div>
              <h3>Начните диалог</h3>
              <p>Задайте вопрос по документам из базы знаний.<br />Ответ строится только на найденных фрагментах.</p>
            </div>
          {:else}
            {#each messages as msg, i}
              {#if msg.role === 'user'}
                <div class="msg user">
                  <div class="bubble">{msg.text}</div>
                </div>
              {:else}
                <div class="msg assistant">
                  <div class="avatar"><Icon name="cpu" /></div>
                  <div class="msg-body">
                    <div class="bubble">
                      {#if msg.pending && !msg.text}<span class="typing">Идёт ответ…</span>
                      {:else}{msg.text}{/if}
                    </div>
                    {#if msg.sources?.length}
                      <div class="sources">
                        <div class="sources-title"><Icon name="book" /> Источники</div>
                        {#each msg.sources as src, j}
                          <details class="source">
                            <summary>
                              <span class="src-file">{src.file}</span>
                              {#if src.heading}<span class="src-head">{src.heading}</span>{/if}
                              <span class="score">{(src.score * 100).toFixed(0)}%</span>
                            </summary>
                            <p>{src.body || src.text}</p>
                          </details>
                        {/each}
                      </div>
                    {/if}
                  </div>
                </div>
              {/if}
            {/each}
          {/if}
        </div>

        <div class="composer">
          <textarea
            bind:value={query}
            placeholder="Вопрос по базе знаний…"
            rows="1"
            on:keydown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); ask(); } }}
          ></textarea>
          <button class="send" disabled={busy || !query.trim()} on:click={ask} title="Отправить">
            <Icon name="send" />
          </button>
        </div>
      </section>
    {:else if tab === 'docs'}
      <section class="page">
        <header class="page-head">
          <div>
            <h1>База знаний</h1>
            <p class="muted">{docs.length} документов в индексе</p>
          </div>
          <div class="head-actions">
            <button class="btn ghost" on:click={() => reindex(false)}><Icon name="refresh" /> Переиндексация</button>
            <button class="btn ghost" on:click={() => reindex(true)}>Полная пересборка</button>
          </div>
        </header>

        <div class="dropzone"
             on:dragover={(event) => event.preventDefault()}
             on:drop={handleDrop}
             role="button" tabindex="0">
          <input bind:this={fileInput} type="file" hidden
                 on:change={(e) => (uploadFile = e.currentTarget.files?.[0] || null)} />
          <div class="dz-inner">
            <Icon name="upload" />
            {#if uploadFile}
              <b>{uploadFile.name}</b>
              <button class="btn" on:click={upload}>Загрузить</button>
            {:else}
              <span>Перетащите файл сюда или <a href="#" on:click|preventDefault={() => fileInput?.click()}>выберите</a></span>
              <span class="muted">.txt, .md, .pdf (с текстовым слоем), .docx</span>
            {/if}
          </div>
        </div>

        <div class="toolbar">
          <select bind:value={statusFilter}>
            <option value="all">Все статусы</option>
            <option value="действует">Действует</option>
            <option value="архив">Архив</option>
          </select>
        </div>

        <div class="cards">
          {#each filteredDocs as d (d.path)}
            <div class="card">
              <div class="card-top">
                <div class="card-icon"><Icon name={typeIcon(d.type)} /></div>
                <div class="card-name" title={d.file}>{d.file}</div>
                <span class="pill">{d.status || 'действует'}</span>
              </div>
              <div class="card-meta">
                <span>{d.type || '—'}</span>
                <span>{fmtSize(d.size)}</span>
                {#if d.date}<span>{d.date}</span>{/if}
              </div>
              <div class="card-actions">
                <a class="btn sm ghost" href="/api/documents/download/{encodeURIComponent(d.file)}"><Icon name="download" /> Скачать</a>
                <button class="btn sm danger" on:click={() => removeDoc(d.file)}><Icon name="trash" /> Удалить</button>
              </div>
            </div>
          {:else}
            <div class="empty small">
              <Icon name="book" />
              <p>Документов нет — загрузите первый файл.</p>
            </div>
          {/each}
        </div>
      </section>
    {:else if tab === 'templates'}
      <section class="page">
        <header class="page-head">
          <div>
            <h1>Шаблоны документов</h1>
            <p class="muted">Генерация DOCX из шаблонов с заполнением полей</p>
          </div>
        </header>

        {#if templates.length === 0}
          <div class="empty small"><Icon name="file" /><p>Шаблоны не найдены. Разместите .docx и manifest.yaml в каталоге шаблонов.</p></div>
        {:else}
          <div class="panel">
            <label class="field">Шаблон
              <select value={selectedTemplate?.template} on:change={(e) => { const t = templates.find((x) => x.template === e.currentTarget.value); if (t) selectTemplate(t); }}>
                {#each templates as t}<option value={t.template}>{t.template}</option>{/each}
              </select>
            </label>
            {#if selectedTemplate}
              <p class="muted">{selectedTemplate.file}</p>
              <form on:submit|preventDefault={generateDoc}>
                {#each selectedTemplate.fields as field}
                  <label class="field">{field.name} {field.required ? '(обязательно)' : ''} · {field.source}
                    <input bind:value={draft[field.name]} placeholder={field.type === 'date' ? 'dd.mm.yyyy' : ''} />
                  </label>
                {/each}
                <button class="btn" type="submit"><Icon name="file" /> Сгенерировать DOCX</button>
              </form>
              {#if generatedUrl}
                <p><a class="btn ghost" href={generatedUrl} download><Icon name="download" /> Скачать DOCX</a></p>
              {/if}
            {/if}
          </div>
          <p class="muted note">Пустые поля source=search/llm заполняются сервером из индекса/LLM; user-поля вводите сами.</p>
        {/if}
      </section>
    {:else if tab === 'settings'}
      <section class="page">
        <header class="page-head">
          <div>
            <h1>Настройки</h1>
            <p class="muted">Режим инференса, параметры LLM и поиска</p>
          </div>
        </header>

        <div class="grid2">
          <div class="panel">
            <label class="field">Режим инференса
              <select value={currentMode} on:change={(e) => setMode(e.currentTarget.value)}>
                <option value="auto">Авто</option>
                <option value="cpu">CPU</option>
                <option value="gpu">GPU (Vulkan)</option>
              </select>
            </label>
            <h3>LLM</h3>
            <div class="fields2">
              <label class="field">Temperature <input type="number" step="0.05" bind:value={form.llm.temperature} /></label>
              <label class="field">Max tokens <input type="number" bind:value={form.llm.max_tokens} /></label>
              <label class="field">Context <input type="number" bind:value={form.llm.n_ctx} /></label>
              <label class="field">Threads (0 — авто) <input type="number" bind:value={form.llm.n_threads} /></label>
            </div>
            <h3>Поиск</h3>
            <div class="fields2">
              <label class="field">Top-k <input type="number" bind:value={form.search.top_k} /></label>
              <label class="field">BM25 вес <input type="number" step="0.05" bind:value={form.search.bm25_weight} /></label>
              <label class="field">Векторный вес <input type="number" step="0.05" bind:value={form.search.dense_weight} /></label>
            </div>
            <button class="btn" on:click={saveSettings}>Сохранить настройки</button>
          </div>
          <div class="panel">
            <h3 style="margin-top:0">Модели</h3>
            <p>LLM: {system?.llm?.model || health?.llm?.model || '—'}</p>
            <p>Эмбеддер: {system?.embedder?.model || '—'} ({system?.embedder?.device || 'auto'})</p>
            <p class="muted">Смена модели LLM в интерфейсе — следующий этап; сейчас переключаются режимы CPU/GPU.</p>
          </div>
        </div>
      </section>
    {:else if tab === 'system'}
      <section class="page">
        <header class="page-head">
          <div>
            <h1>Система</h1>
            <p class="muted">Железо и диагностика</p>
          </div>
          <button class="btn ghost" on:click={detect}><Icon name="refresh" /> Перепроверить железо</button>
        </header>

        <div class="grid2">
          <div class="panel">
            <h3 style="margin-top:0">Железо</h3>
            <p>CPU: {system?.cpu?.model || '—'} ({system?.cpu?.cores ?? 0} ядер / {system?.cpu?.threads ?? 0} потоков)</p>
            <p>RAM: {system?.ram_gb ? system.ram_gb.toFixed(1) : '—'} ГБ</p>
            <p>GPU: {system?.gpu?.length ? system.gpu.map((g) => g.model).join(', ') : 'не детектированы'}</p>
          </div>
          <div class="panel">
            <h3 style="margin-top:0">Диагностика</h3>
            <p>Режим: {modeLabel(currentMode)}</p>
            <p>LLM: {system?.llm?.model || '—'} — {system?.llm?.loaded ? 'загружен' : 'не загружен'}</p>
            <p>Порт LLM: {system?.llm?.port ?? '—'}</p>
            <p>Эмбеддер: {system?.embedder?.model || '—'}</p>
            <p class="muted">{system?.note || ''}</p>
          </div>
        </div>
      </section>
    {/if}
  </main>
</div>

<style>
  .shell {
    display: flex;
    min-height: 100vh;
  }

  /* ── Сайдбар (как в rag-web-ui) ─────────────────────────── */
  .sidebar {
    width: 320px;
    flex-shrink: 0;
    border-right: 1px solid var(--border);
    background: var(--bg);
    display: flex;
    flex-direction: column;
    position: sticky;
    top: 0;
    height: 100vh;
  }
  .logo {
    display: flex;
    gap: 12px;
    align-items: center;
    padding: 20px 18px;
    border-bottom: 1px solid var(--border);
  }
  .logo-mark {
    width: 44px;
    height: 44px;
    border-radius: 11px;
    background: var(--primary);
    color: var(--primary-fg);
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 24px;
  }
  .logo-text {
    display: flex;
    flex-direction: column;
    line-height: 1.25;
  }
  .logo-text b {
    font-size: 22px;
    letter-spacing: 0.04em;
  }
  .logo-text span {
    font-size: 14px;
    color: var(--muted);
  }
  .nav {
    padding: 16px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  /* ── Ветка чатов (история) ─────────────────────────────── */
  .chats-block {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border);
  }
  .chats-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 16px 8px;
    font-size: 15px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
  }
  .chat-new {
    width: 32px;
    height: 32px;
    border-radius: 7px;
    background: transparent;
    color: var(--muted);
    border: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .chat-new:hover {
    color: var(--fg);
    border-color: var(--muted);
  }
  .chats-empty {
    padding: 6px 16px;
    font-size: 15px;
    color: var(--muted);
  }
  .chats-list {
    flex: 1;
    overflow-y: auto;
    padding: 0 8px 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .chat-item {
    display: flex;
    align-items: center;
    gap: 4px;
    border-radius: 8px;
  }
  .chat-item.active {
    background: var(--accent);
  }
  .chat-open {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    padding: 9px 10px;
    background: transparent;
    border: 0;
    color: var(--fg);
    text-align: left;
  }
  .chat-title {
    font-size: 16px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .chat-time {
    font-size: 13px;
    color: var(--muted);
  }
  .chat-del {
    width: 32px;
    height: 32px;
    border-radius: 7px;
    background: transparent;
    color: var(--muted);
    border: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    opacity: 0;
    flex-shrink: 0;
  }
  .chat-item:hover .chat-del,
  .chat-item.active .chat-del {
    opacity: 1;
  }
  .chat-del:hover {
    color: var(--danger);
  }
  .nav-item {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 12px 14px;
    border: 0;
    border-radius: 9px;
    background: transparent;
    color: var(--muted);
    font-size: 18px;
    cursor: pointer;
    text-align: left;
  }
  .nav-item:hover {
    background: var(--card-hover);
    color: var(--fg);
  }
  .nav-item.active {
    background: var(--accent);
    color: var(--fg);
    font-weight: 500;
  }
  .sidebar-footer {
    padding: 16px 18px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 15px;
    color: var(--muted);
  }
  .status-line {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--destructive);
    flex-shrink: 0;
  }
  .dot.on {
    background: hsl(142 70% 45%);
  }

  /* ── Основная область ───────────────────────────────────── */
  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    padding: 24px 28px;
    max-width: 1100px;
    width: 100%;
    margin: 0 auto;
    box-sizing: border-box;
  }
  .page-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 16px;
    margin-bottom: 20px;
    flex-wrap: wrap;
  }
  h1 {
    margin: 0;
    font-size: 30px;
    font-weight: 600;
  }
  h3 {
    margin: 20px 0 10px;
    font-size: 17px;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  .muted {
    color: var(--muted);
    margin: 4px 0 0;
  }
  .head-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  /* ── Кнопки и поля ──────────────────────────────────────── */
  .btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    background: var(--primary);
    color: var(--primary-fg);
    border: 1px solid transparent;
    border-radius: 8px;
    padding: 10px 16px;
    font-size: 16px;
    font-weight: 500;
    cursor: pointer;
    text-decoration: none;
  }
  .btn:hover {
    opacity: 0.9;
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .btn.ghost {
    background: transparent;
    color: var(--fg);
    border-color: var(--border);
  }
  .btn.danger {
    background: transparent;
    color: var(--destructive);
    border-color: var(--border);
  }
  .btn.sm {
    padding: 7px 12px;
    font-size: 14px;
  }
  .field {
    display: block;
    margin: 10px 0;
    font-size: 16px;
    color: var(--muted);
  }
  .field input,
  .field select {
    display: block;
    width: 100%;
    margin-top: 5px;
    background: var(--bg);
    color: var(--fg);
    border: 1px solid var(--input);
    border-radius: 8px;
    padding: 10px 12px;
    font-size: 17px;
    box-sizing: border-box;
  }
  .fields2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0 16px;
  }
  .panel {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 18px;
  }
  .grid2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
    align-items: start;
  }
  .alert {
    margin: 12px 28px 0;
    padding: 12px 16px;
    border-radius: 10px;
    font-size: 16px;
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .alert.error {
    background: var(--error-bg);
    border: 1px solid var(--error-border);
  }
  .alert.ok {
    background: var(--success-bg);
    border: 1px solid var(--success-border);
  }
  .note {
    font-size: 15px;
  }

  /* ── Чат ────────────────────────────────────────────────── */
  .chat-page {
    height: calc(100vh - 48px);
    max-width: none;
  }
  .transcript {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 20px;
    padding: 8px 4px 16px;
  }
  .empty {
    margin: auto;
    text-align: center;
    color: var(--muted);
    max-width: 380px;
  }
  .empty.small {
    margin: 40px auto;
  }
  .empty-icon {
    width: 56px;
    height: 56px;
    margin: 0 auto 14px;
    border-radius: 16px;
    background: var(--card);
    border: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 26px;
  }
  .empty h3 {
    color: var(--fg);
    text-transform: none;
    letter-spacing: 0;
    margin-bottom: 6px;
  }
  .msg {
    display: flex;
    gap: 10px;
  }
  .msg.user {
    justify-content: flex-end;
  }
  .msg.user .bubble {
    background: var(--accent);
    border: 1px solid var(--border);
    border-radius: 14px 14px 4px 14px;
    padding: 14px 18px;
    max-width: 78%;
    white-space: pre-wrap;
    font-size: 19px;
    line-height: 1.55;
  }
  .msg.assistant {
    justify-content: flex-start;
  }
  .avatar {
    width: 34px;
    height: 34px;
    border-radius: 9px;
    background: var(--card);
    border: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
    flex-shrink: 0;
  }
  .msg-body {
    max-width: 75%;
    min-width: 0;
  }
  .msg.assistant .bubble {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 4px 14px 14px 14px;
    padding: 14px 18px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 19px;
    line-height: 1.55;
  }
  .typing {
    color: var(--muted);
    font-style: italic;
  }
  .sources {
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .sources-title {
    font-size: 15px;
    color: var(--muted);
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .source {
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0;
    font-size: 15px;
  }
  .source summary {
    cursor: pointer;
    padding: 7px 10px;
    display: flex;
    gap: 8px;
    align-items: center;
    list-style: none;
  }
  .source summary::-webkit-details-marker {
    display: none;
  }
  .src-file {
    font-weight: 500;
  }
  .src-head {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .score {
    margin-left: auto;
    background: var(--accent);
    border-radius: 999px;
    padding: 3px 10px;
    font-size: 14px;
    color: var(--muted);
    flex-shrink: 0;
  }
  .source p {
    margin: 0;
    padding: 8px 10px;
    border-top: 1px solid var(--border);
    color: var(--muted);
    white-space: pre-wrap;
    max-height: 160px;
    overflow-y: auto;
  }
  .composer {
    display: flex;
    gap: 8px;
    align-items: flex-end;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 8px 8px 8px 14px;
  }
  .composer:focus-within {
    border-color: var(--muted);
  }
  .composer textarea {
    flex: 1;
    background: transparent;
    color: var(--fg);
    border: 0;
    resize: none;
    font-size: 18px;
    font-family: inherit;
    line-height: 1.5;
    max-height: 160px;
    outline: none;
  }
  .send {
    width: 38px;
    height: 38px;
    border-radius: 10px;
    background: var(--primary);
    color: var(--primary-fg);
    border: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    font-size: 16px;
    flex-shrink: 0;
  }
  .send:disabled {
    opacity: 0.4;
    cursor: default;
  }

  /* ── База знаний ────────────────────────────────────────── */
  .dropzone {
    border: 1.5px dashed var(--border);
    border-radius: 12px;
    padding: 8px;
    margin-bottom: 16px;
    cursor: pointer;
    transition: border-color 0.15s, background 0.15s;
  }
  .dropzone:hover,
  .dropzone:focus {
    border-color: var(--muted);
    background: var(--card);
    outline: none;
  }
  .dz-inner {
    display: flex;
    gap: 12px;
    align-items: center;
    justify-content: center;
    padding: 20px;
    color: var(--muted);
    font-size: 16px;
    flex-wrap: wrap;
  }
  .dz-inner a {
    color: var(--fg);
    text-decoration: underline;
  }
  .toolbar {
    display: flex;
    gap: 10px;
    margin-bottom: 14px;
  }
  .toolbar select {
    background: var(--bg);
    color: var(--fg);
    border: 1px solid var(--input);
    border-radius: 8px;
    padding: 9px 12px;
    font-size: 16px;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 14px;
  }
  .card {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .card:hover {
    border-color: var(--muted);
  }
  .card-top {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .card-icon {
    width: 34px;
    height: 34px;
    border-radius: 9px;
    background: var(--accent);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
    flex-shrink: 0;
  }
  .card-name {
    font-weight: 500;
    font-size: 16px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    flex: 1;
  }
  .pill {
    font-size: 14px;
    border-radius: 999px;
    padding: 4px 11px;
    background: var(--accent);
    color: var(--muted);
    flex-shrink: 0;
  }
  .card-meta {
    display: flex;
    gap: 12px;
    font-size: 15px;
    color: var(--muted);
  }
  .card-actions {
    display: flex;
    gap: 8px;
    margin-top: auto;
  }

  @media (max-width: 900px) {
    .shell {
      flex-direction: column;
    }
    .sidebar {
      width: 100%;
      height: auto;
      position: static;
      border-right: 0;
      border-bottom: 1px solid var(--border);
    }
    .nav {
      flex-direction: row;
      overflow-x: auto;
    }
    .chats-block {
      border-top: 0;
      max-height: 180px;
    }
    .sidebar-footer {
      display: none;
    }
    .grid2,
    .fields2 {
      grid-template-columns: 1fr;
    }
    .chat-page {
      height: auto;
      min-height: 70vh;
    }
    .msg.user .bubble,
    .msg-body {
      max-width: 92%;
    }
  }
</style>
