export const examples = [
  {
    title: "Two classes, one property",
    styles: `.compact {
  padding: 4px;
}

.btn {
  padding: 12px 24px;
  border: 0;
  border-radius: 6px;
  background: #2457d6;
  color: white;
}
`,
    html: `<main>
  <!-- compact comes last here, and still does nothing -->
  <button id="save" class="btn compact">Save</button>
</main>
`,
    select: "#save",
    property: "padding",
  },
  {
    title: "A rule from far away",
    styles: `.danger {
  color: crimson;
}

.toolbar button {
  color: black;
}

.toolbar button:hover {
  color: royalblue;
}
`,
    html: `<div class="toolbar">
  <button>Copy</button>
  <button class="danger">Delete</button>
</div>
`,
    select: ".danger",
    property: "color",
  },
  {
    title: "Layers beat specificity",
    styles: `@layer reset, components;

@layer components {
  #title.big.big {
    font-size: 40px;
  }
}

h1 {
  font-size: 20px;
}
`,
    html: `<main>
  <h1 id="title" class="big">Not so big</h1>
</main>
`,
    select: "#title",
    property: "font-size",
  },
  {
    title: "A component with variants",
    styles: `@tokens color {
  --brand: #2457d6;
  --danger: #b3261e;
}

@recipe button {
  @axis tone(primary, danger) default(primary);
  @axis size(md, lg) default(md);

  border: 0;
  border-radius: 6px;
  color: white;

  @variant tone(primary) { background-color: var(--brand); }
  @variant tone(danger) { background-color: var(--danger); }
  @variant size(md) { padding: 8px 16px; }
  @variant size(lg) { padding: 14px 28px; }
}
`,
    html: `<main>
  <button class="button">Save</button>
  <button class="button danger lg">Delete</button>

  <!-- Two mistakes for Ubis to find -->
  <button class="button dnager">Delete</button>
  <button class="button primary danger">Delete</button>
</main>
`,
    select: ".lg",
    property: "background-color",
  },
  {
    title: "Components that disagree",
    styles: `@recipe button {
  padding: 8px 16px;
  border: 1px solid;
}

@recipe compact {
  padding: 4px;
}

/* Both set the padding. Which one did you want? */
@recipe checkout {
  @compose button, compact;
  font-weight: 600;
}
`,
    html: `<main>
  <button class="button compact checkout">Pay</button>
</main>
`,
    select: ".checkout",
    property: "padding",
  },
];
