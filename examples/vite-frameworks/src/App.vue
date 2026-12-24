<script setup>
import { ref } from "vue";
const tone = ref("");
const large = ref(false);
</script>

<template>
  <button id="static" class="button danger lg">Static</button>
  <button id="dynamic" class="button" :class="[tone, { lg: large }]">Dynamic</button>
  <button id="set-danger" @click="tone = 'danger'">danger</button>
  <button id="toggle-size" @click="large = !large">size</button>
</template>

<!-- Scoped styles get an attribute added; recipe classes are untouched. -->
<style scoped>
#toggle-size {
  opacity: 0.9;
}
</style>
