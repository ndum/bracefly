<script lang="ts">
  import Chart from "./Chart.svelte";
  let { rows = [], ...rest }: Props = $props();
  let count = $state(0); $: doubled = count * 2; // a comment
</script>

<svelte:head><title>Tides {count}</title></svelte:head>
{#if rows.length > 3 && open}
  <button on:click={() => (count += 1)} class="a {open ? 'b' : ''}" disabled={!open} {...rest}>{count}</button>
{:else if count === 0}
  {#each rows as row, index (row.id)}<p>{row.height.toFixed(2)} It's {`${index} m`}</p>{:else}none{/each}
{/if}
{#await load() then { value }}{@html value}{:catch error}{error.message}{/await}
<Chart {rows} bind:value={count} style="color: red" title={{ a: 1 }} onclick={() => {
  count = { a: 1 }.a;
}} />
<p title={"a } b"}>{count === "}" ? '{' : 2} and text</p>

<style>
  p { color: #001f3f; }
</style>
