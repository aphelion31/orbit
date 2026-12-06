import { Link } from "react-router";

export default function NotFoundPage() {
  return (
    <main className="flex min-h-screen flex-col items-center justify-center p-6 text-center">
      <h1 className="text-lg font-semibold">Page not found</h1>
      <Link to="/" className="klyro-btn-primary mt-4 inline-flex h-9 items-center px-4 text-xs">
        Back to Links
      </Link>
    </main>
  );
}
