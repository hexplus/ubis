<script>
  let tone = $state("");
  let large = $state(false);
</script>

<button id="static" class="button danger lg">Static</button>
<button id="dynamic" class={["button", tone, { lg: large }]}>Dynamic</button>
<button id="set-danger" onclick={() => (tone = "danger")}>danger</button>
<button id="toggle-size" onclick={() => (large = !large)}>size</button>
