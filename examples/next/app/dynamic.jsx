"use client";
import { useState } from "react";

export function Dynamic({ id, initial = "", controls }) {
  const [tone, setTone] = useState(initial);
  const [large, setLarge] = useState(false);
  return (
    <>
      <button id={id} className={`button ${tone} ${large ? "lg" : ""}`}>Dynamic</button>
      {controls && (
        <>
          <button id="set-danger" onClick={() => setTone("danger")}>danger</button>
          <button id="toggle-size" onClick={() => setLarge((l) => !l)}>size</button>
        </>
      )}
    </>
  );
}
