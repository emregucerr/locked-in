import { SignIn } from "@clerk/nextjs";

export default function Page() {
  return (
    <div className="card" style={{ marginTop: 16 }}>
      <SignIn
        routing="path"
        path="/sign-in"
        signUpUrl="/sign-up"
        forceRedirectUrl="/"
      />
    </div>
  );
}
