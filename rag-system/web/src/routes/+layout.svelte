<script>
  import { onMount } from 'svelte';
  let theme = 'dark';

  onMount(() => {
    const saved = localStorage.getItem('rag-theme');
    if (saved) {
      theme = saved;
      document.documentElement.dataset.theme = theme;
    } else {
      document.documentElement.dataset.theme = 'dark';
    }
  });

  function toggleTheme() {
    theme = theme === 'dark' ? 'light' : 'dark';
    document.documentElement.dataset.theme = theme;
    localStorage.setItem('rag-theme', theme);
  }

  export { theme, toggleTheme };
</script>

<slot></slot>

<style>
  :global(html),
  :global(body) {
    margin: 0;
    min-height: 100%;
  }
  :global(body) {
    font-family: 'Inter', system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif;
    background: var(--bg);
    color: var(--fg);
    font-size: 18px;
    line-height: 1.6;
  }
  :global(:root) {
    /* Тёмная палитра по rag-web-ui (hsl(222.2 84% 4.9%) и др.) */
    --bg: hsl(222.2 84% 4.9%);
    --fg: hsl(210 40% 98%);
    --muted: hsl(215 20.2% 80%);
    --card: hsl(217.2 32.6% 11%);
    --card-hover: hsl(217.2 32.6% 16%);
    --border: hsl(217.2 32.6% 26%);
    --input: hsl(217.2 32.6% 26%);
    --primary: hsl(210 40% 98%);
    --primary-fg: hsl(222.2 47.4% 11.2%);
    --accent: hsl(217.2 32.6% 17.5%);
    --destructive: hsl(0 72% 51%);
    --success-bg: hsl(142 70% 12%);
    --success-border: hsl(142 60% 25%);
    --error-bg: hsl(0 62.8% 14%);
    --error-border: hsl(0 62.8% 30.6%);
  }
  :global([data-theme='light']) {
    --bg: hsl(210 40% 98%);
    --fg: hsl(222.2 47.4% 11.2%);
    --muted: hsl(215 16% 36%);
    --card: hsl(0 0% 100%);
    --card-hover: hsl(210 40% 96%);
    --border: hsl(214.3 31.8% 84%);
    --input: hsl(214.3 31.8% 84%);
    --primary: hsl(222.2 47.4% 11.2%);
    --primary-fg: hsl(210 40% 98%);
    --accent: hsl(210 40% 96%);
    --destructive: hsl(0 84.2% 60.2%);
    --success-bg: hsl(142 70% 95%);
    --success-border: hsl(142 60% 70%);
    --error-bg: hsl(0 86.2% 97%);
    --error-border: hsl(0 93.3% 80%);
  }
</style>
