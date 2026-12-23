<script>
  import { onMount } from 'svelte';

  let tab = 'chat';
  let health = null;
  let system = null;
  let docs = [];
  let templates = [];
  let selectedTemplate = null;
  let draft = {};
  let generatedUrl = '';
  let token = '';
  let query = '';
  let answer = '';
  let sources = [];
  let busy = false;
  let error = '';
  let statusMsg = '';
  let uploadFile = null;
  let fileInput = null;
  let statusFilter = 'all';
  let theme = 'dark';
  let form = {
    llm: { temperature: 0.2, max_tokens: 512, n_ctx: 4096, n_threads: 0 },
    search: { top_k: 5, bm25_weight: 0.45, dense_weight: 0.55 }
  };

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
    const saved = localStorage.getItem('rag-theme');
    if (saved) {
      theme = saved;
      document.documentElement.dataset.theme = theme;
    }
    loadAll();
  });

  function setTheme(next) {
    theme = next;
    document.documentElement.dataset.theme = theme;
    localStorage.setItem('rag-theme', theme);
  }

  function modeLabel(mode) {
    return mode === 'gpu' ? 'GPU (Vulkan)' : mode === 'cpu' ? 'CPU' : 'Авто';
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

  async function ask() {
    if (!query.trim() || busy) return;
    busy = true;
    error = '';
    answer = '';
    sources = [];
    try {
      const search = await api('/api/search', {
        method: 'POST',
        body: JSON.stringify({ query: query.trim(), limit: 5 })
      });
      sources = search.results || [];

      const res = await fetch('/api/chat', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'X-CSRF-Token': token
        },
        body: JSON.stringify({ query: query.trim(), limit: 5 })
      });
      if (!res.ok) throw new Error(await res.text());

      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      let buffer = '';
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
              if (data !== '[DONE]') answer += data;
            }
          }
        }
      }
    } catch (e) {
      error = e.message;
    } finally {
      busy = false;
      await loadAll();
    }
  }

  async function upload() {
    if (!uploadFile) return;
    statusMsg = '';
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
      await loadAll();
    } catch (e) {
      error = e.message;
    }
  }

  function handleDrop(event) {
    event.preventDefault();
    uploadFile = event.dataTransfer.files?.[0] || null;
  }

  function goTemplates() {
    tab = 'templates';
    if (templates.length > 0) selectTemplate(templates[0]);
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
    try {
      system = await api('/api/system/detect', { method: 'POST' });
      statusMsg = 'Данные обновлены';
    } catch (e) {
      statusMsg = '';
      error = e.message;
    }
  }

  $: filteredDocs = docs.filter((d) => statusFilter === 'all' || d.status === statusFilter);
</script>

<div class="app">
  <header class="top">
    <div>
      <h1>RAG-система</h1>
      <p class="muted">Локальный поиск и диалог по документам</p>
    </div>
    <div class="top-right">
      <span class="badge">{modeLabel(health?.runtime?.mode || system?.runtime?.mode || 'auto')}</span>
      <span class="badge">LLM: {system?.llm?.loaded ? 'загружен' : 'не загружен'}</span>
      <span class="badge">Очередь: {system?.llm?.queue ?? 0}</span>
      <button class="ghost" on:click={() => setTheme(theme === 'dark' ? 'light' : 'dark')}>
        {theme === 'dark' ? 'Светлая тема' : 'Тёмная тема'}
      </button>
    </div>
  </header>

  <nav class="tabs">
    <button class:active={tab === 'chat'} on:click={() => (tab = 'chat')}>Чат</button>
    <button class:active={tab === 'docs'} on:click={() => (tab = 'docs')}>База знаний</button>
    <button class:active={tab === 'templates'} on:click={() => (tab = 'templates')}>Шаблоны</button>
    <button class:active={tab === 'settings'} on:click={() => (tab = 'settings')}>Настройки</button>
    <button class:active={tab === 'system'} on:click={() => (tab = 'system')}>Система</button>
  </nav>

  {#if error}<div class="error">{error}</div>{/if}
  {#if statusMsg}<div class="status">{statusMsg}</div>{/if}

  {#if tab === 'chat'}
    <section class="grid">
      <div class="panel chat">
        <h2>Чат</h2>
        <div class="transcript">
          {#if answer}
            {#each sources as src, i}
              <div class="source"><b>{src.file}</b>{src.heading ? ` — ${src.heading}` : ''}<br />{src.body}</div>
            {/each}
            <div class="answer">{answer}</div>
          {:else}
            <p class="muted">Задайте вопрос по документам. Источники и ответ появятся здесь.</p>
          {/if}
        </div>
        <div class="composer">
          <textarea bind:value={query} placeholder="Вопрос по базе знаний…" rows="3"></textarea>
          <button disabled={busy || !query.trim()} on:click={ask}>{busy ? 'Идёт ответ…' : 'Ответить'}</button>
        </div>
        <div class="chat-actions">
          <button class="ghost" type="button" on:click={goTemplates}>Сгенерировать DOCX</button>
        </div>
      </div>
      <aside class="panel">
        <h2>Источники</h2>
        {#if sources.length === 0}
          <p class="muted">Появится после вопроса.</p>
        {:else}
          {#each sources as src}
            <div class="source"><b>{src.file}</b>{src.heading ? ` — ${src.heading}` : ''}<br />{src.body}</div>
          {/each}
        {/if}
        <h3>Режим</h3>
        <p>Текущий: {modeLabel(health?.runtime?.mode || system?.runtime?.mode || 'auto')}. GPU — Vulkan, CPU — обычный режим.</p>
      </aside>
    </section>
  {:else if tab === 'docs'}
    <section class="panel">
      <div class="toolbar">
        <h2>База знаний</h2>
        <div>
          <input bind:value={statusFilter} type="search" placeholder="Фильтр по статусу" />
          <button on:click={() => reindex(false)}>Переиндексация</button>
          <button class="ghost" on:click={() => reindex(true)}>Полный пересбор</button>
        </div>
      </div>
      <div class="upload" on:dragover={(event) => event.preventDefault()} on:dragleave={() => (uploadFile = null)} on:drop={handleDrop} role="button" tabindex="0">
        <input bind:this={fileInput} type="file" on:change={(e) => (uploadFile = e.currentTarget.files?.[0] || null)} />
        <button disabled={!uploadFile} on:click={upload}>Загрузить</button>
        <span class="muted">Перетащите файл здесь или выберите: .txt, .md, .pdf (с текстовым слоем), .docx</span>
      </div>
      <table>
        <thead><tr><th>Файл</th><th>Тип</th><th>Размер</th><th>Дата</th><th>Статус</th><th></th></tr></thead>
        <tbody>
          {#each filteredDocs as d (d.path)}
            <tr>
              <td>{d.file}</td>
              <td>{d.type}</td>
              <td>{d.size ? `${(d.size / 1024).toFixed(1)} КБ` : '—'}</td>
              <td>{d.date || '—'}</td>
              <td>{d.status || 'действует'}</td>
              <td><button class="ghost" on:click={() => removeDoc(d.file)}>Удалить</button></td>
            </tr>
          {:else}
            <tr><td colspan="6" class="muted">Документов нет</td></tr>
          {/each}
        </tbody>
      </table>
    </section>
  {:else if tab === 'templates'}
    <section class="panel">
      <h2>Шаблоны документов</h2>
      {#if templates.length === 0}
        <p class="muted">Шаблоны не найдены. Разместите .docx и manifest.yaml в каталоге шаблонов.</p>
      {:else}
        <div class="toolbar">
          <label>Шаблон
            <select value={selectedTemplate?.template} on:change={(e) => { const t = templates.find((x) => x.template === e.currentTarget.value); if (t) selectTemplate(t); }}>
              {#each templates as t}
                <option value={t.template}>{t.template}</option>
              {/each}
            </select>
          </label>
        </div>
        {#if selectedTemplate}
          <p class="muted">{selectedTemplate.file}</p>
          <form on:submit|preventDefault={generateDoc}>
            {#each selectedTemplate.fields as field}
              <label>{field.name} {field.required ? '(обязательно)' : ''} · {field.source}
                <input bind:value={draft[field.name]} placeholder={field.type === 'date' ? 'dd.mm.yyyy' : ''} />
              </label>
            {/each}
            <button type="submit">Сгенерировать DOCX</button>
          </form>
          {#if generatedUrl}
            <p><a href={generatedUrl} download>Скачать DOCX</a></p>
          {/if}
        {/if}
      {/if}
      <div class="notice">Заполнение — через rdocx, с проверкой read-back. Пустые поля source=search/llm заполняются сервером из индекса/LLM; user-поля вводите сами.</div>
    </section>
  {:else if tab === 'settings'}
    <section class="grid two">
      <div class="panel">
        <h2>Настройки</h2>
        <label>Режим инференса
          <select value={health?.runtime?.mode || system?.runtime?.mode || 'auto'} on:change={(e) => setMode(e.currentTarget.value)}>
            <option value="auto">Авто</option>
            <option value="cpu">CPU</option>
            <option value="gpu">GPU (Vulkan)</option>
          </select>
        </label>
        <h3>LLM</h3>
        <label>Temperature <input type="number" step="0.05" bind:value={form.llm.temperature} /></label>
        <label>Max tokens <input type="number" bind:value={form.llm.max_tokens} /></label>
        <label>Context <input type="number" bind:value={form.llm.n_ctx} /></label>
        <label>Threads (0 — авто) <input type="number" bind:value={form.llm.n_threads} /></label>
        <h3>Поиск</h3>
        <label>Top-k <input type="number" bind:value={form.search.top_k} /></label>
        <label>BM25 вес <input type="number" step="0.05" bind:value={form.search.bm25_weight} /></label>
        <label>Векторный вес <input type="number" step="0.05" bind:value={form.search.dense_weight} /></label>
        <button on:click={saveSettings}>Сохранить настройки</button>
      </div>
      <div class="panel">
        <h2>Модели</h2>
        <p>LLM: {system?.llm?.model || '—'}</p>
        <p>Эмбеддер: {system?.embedder?.model || '—'} ({system?.embedder?.device || 'auto'})</p>
        <p class="muted">Смена модели LLM в интерфейсе — следующий этап; сейчас переключаются режимы CPU/GPU.</p>
      </div>
    </section>
  {:else if tab === 'system'}
    <section class="grid two">
      <div class="panel">
        <h2>Железо</h2>
        <p>CPU: {system?.cpu?.model || '—'} ({system?.cpu?.cores ?? 0} ядер / {system?.cpu?.threads ?? 0} потоков)</p>
        <p>RAM: {system?.ram_gb ? system.ram_gb.toFixed(1) : '—'} ГБ</p>
        <p>GPU: {system?.gpu?.length ? system.gpu.map((g) => g.model).join(', ') : 'не детектированы'}</p>
        <button on:click={detect}>Перепроверить железо</button>
      </div>
      <div class="panel">
        <h2>Диагностика</h2>
        <p>Режим: {modeLabel(system?.runtime?.mode || 'auto')}</p>
        <p>LLM: {system?.llm?.model || '—'} — {system?.llm?.loaded ? 'загружен' : 'не загружен'}</p>
        <p>Порт LLM: {system?.llm?.port ?? '—'}</p>
        <p>Эмбеддер: {system?.embedder?.model || '—'}</p>
        <p class="muted">{system?.note || 'Деталки обнаружения Vulkan — следующий этап.'}</p>
      </div>
    </section>
  {/if}
</div>

<style>
  :global(html),
  :global(body) {
    margin: 0;
    min-height: 100%;
  }
  :global(body) {
    font-family: system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
    background: var(--bg, #0f1720);
    color: var(--fg, #e8eef5);
  }
  .app {
    max-width: 1180px;
    margin: 0 auto;
    padding: 20px;
  }
  .top {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    align-items: flex-start;
    flex-wrap: wrap;
  }
  h1 {
    margin: 0;
    font-size: 24px;
  }
  h2 {
    margin-top: 0;
    font-size: 20px;
  }
  h3 {
    margin: 18px 0 8px;
    font-size: 15px;
  }
  .muted {
    color: var(--muted, #8ea3b8);
  }
  .top-right {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .badge {
    background: var(--card, #182230);
    border: 1px solid var(--border, #263445);
    border-radius: 999px;
    padding: 5px 10px;
    font-size: 13px;
  }
  .tabs {
    display: flex;
    gap: 8px;
    margin: 18px 0 14px;
    flex-wrap: wrap;
  }
  .tabs button {
    background: transparent;
    color: var(--fg, #e8eef5);
    border: 1px solid var(--border, #263445);
    border-radius: 8px;
    padding: 8px 14px;
    cursor: pointer;
  }
  .tabs button.active {
    background: var(--accent, #3b82f6);
    border-color: var(--accent, #3b82f6);
    color: white;
  }
  .grid {
    display: grid;
    grid-template-columns: 2fr 1fr;
    gap: 16px;
    align-items: start;
  }
  .grid.two {
    grid-template-columns: 1fr 1fr;
  }
  .panel {
    background: var(--card, #141d29);
    border: 1px solid var(--border, #263445);
    border-radius: 14px;
    padding: 18px;
  }
  .chat {
    min-height: 420px;
    display: flex;
    flex-direction: column;
  }
  .transcript {
    flex: 1;
    overflow: auto;
    padding: 12px;
    background: var(--bg, #0f1720);
    border-radius: 10px;
    margin-bottom: 12px;
  }
  .source {
    font-size: 13px;
    color: var(--muted, #8ea3b8);
    border-left: 3px solid var(--accent, #3b82f6);
    padding: 6px 10px;
    margin: 8px 0;
    white-space: pre-wrap;
  }
  .answer {
    white-space: pre-wrap;
    margin-top: 12px;
  }
  .composer {
    display: flex;
    gap: 10px;
    align-items: flex-end;
  }
  textarea {
    flex: 1;
    background: var(--bg, #0f1720);
    color: var(--fg, #e8eef5);
    border: 1px solid var(--border, #263445);
    border-radius: 10px;
    padding: 10px;
    resize: vertical;
  }
  button {
    background: var(--accent, #3b82f6);
    color: white;
    border: 0;
    border-radius: 9px;
    padding: 10px 16px;
    cursor: pointer;
    font-size: 14px;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  button.ghost {
    background: transparent;
    color: var(--fg, #e8eef5);
    border: 1px solid var(--border, #263445);
  }
  .toolbar {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    align-items: center;
  }
  .toolbar div {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    align-items: center;
  }
  input[type='search'],
  input:not([type]),
  select {
    background: var(--bg, #0f1720);
    color: var(--fg, #e8eef5);
    border: 1px solid var(--border, #263445);
    border-radius: 8px;
    padding: 8px 10px;
  }
  .upload {
    display: flex;
    gap: 10px;
    align-items: center;
    margin: 12px 0;
    flex-wrap: wrap;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 14px;
  }
  th,
  td {
    text-align: left;
    padding: 8px;
    border-bottom: 1px solid var(--border, #263445);
  }
  th {
    color: var(--muted, #8ea3b8);
    font-weight: 500;
  }
  label {
    display: block;
    margin: 10px 0;
  }
  label input,
  label select {
    display: block;
    width: 100%;
    margin-top: 4px;
  }
  .notice,
  .error,
  .status {
    border-radius: 10px;
    padding: 10px 12px;
    margin: 10px 0;
  }
  .notice {
    background: var(--card, #182230);
    border: 1px solid var(--border, #263445);
  }
  .error {
    background: #4a1b1b;
    border: 1px solid #a33;
  }
  .status {
    background: #173524;
    border: 1px solid #2b6b45;
  }
  :global([data-theme='light']) {
    --bg: #f4f7fa;
    --fg: #17212b;
    --muted: #5b6b7c;
    --card: #ffffff;
    --border: #d6dfe8;
    --accent: #2563eb;
  }
  @media (max-width: 800px) {
    .grid,
    .grid.two {
      grid-template-columns: 1fr;
    }
  }
</style>