import { SignUp } from "@clerk/nextjs";

export default function Page() {
  return (
    <div className="card" style={{ marginTop: 16 }}>
      <SignUp />
    </div>
  );
}

