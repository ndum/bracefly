<script setup lang="ts">
import { ref, computed } from "vue";
const props = defineProps<{ rows: number[] }>();
const open = ref<boolean>(false); // a comment
</script>

<template>
  <div class="chart" :class="{ open: open && rows.length > 3 }" @click="open = !open" v-if="rows.length">
    <p v-for="(row, index) in rows" :key="row">It's {{ row.toFixed(2) + " m" }} and {{
      index + 1
    }}</p>
    <Chart v-model:value="open" #default="{ item }" title="a" disabled /> <!-- a comment -->
    <slot name="foot">{{ $t("none") }}</slot>
  </div>
</template>

<style lang="scss" scoped>
$sea: #001f3f; // a comment
.chart { color: $sea; &:hover { opacity: .5; } }
</style>
<i18n lang="json">{ "a": 1 }</i18n>
