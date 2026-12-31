import Link from "next/link";
import { Dynamic } from "./dynamic";

// A server component: this button never ships any JavaScript.
export default function Page() {
  return (
    <>
      <button id="static" className="button danger lg">Static</button>
      <Dynamic initial="danger" id="from-server" />
      <Dynamic id="dynamic" controls />
      <Link id="next-page" href="/other">Other page</Link>
    </>
  );
}
