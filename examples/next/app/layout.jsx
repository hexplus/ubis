import "../generated/ubis.css";

export const metadata = { title: "Ubis: Next.js" };

export default function Layout({ children }) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}
