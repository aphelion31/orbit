import { useEffect } from "react";
import { useNavigate } from "react-router";
import { useAuth } from "~/lib/auth";

export default function IndexRoute() {
  const { user, loading } = useAuth();
  const navigate = useNavigate();

  useEffect(() => {
    if (loading) return;
    if (user) {
      navigate("/dashboard", { replace: true });
    } else {
      window.location.assign("/master/auth/login?next=%2Fapps%2Fvenus%2F");
    }
  }, [loading, user, navigate]);

  return null;
}
