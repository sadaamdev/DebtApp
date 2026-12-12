import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

import { authApi, type AuthStatus } from "./api";

export const authKeys = {
  status: ["auth", "status"] as const,
};

const ACTIVITY_THROTTLE_MS = 30_000;

export function useAuthStatus() {
  return useQuery({
    queryKey: authKeys.status,
    queryFn: authApi.status,
    retry: false,
    staleTime: 15_000,
    refetchInterval: 30_000,
    refetchIntervalInBackground: false,
    refetchOnWindowFocus: true,
  });
}

export function useSessionActivity(enabled: boolean) {
  const queryClient = useQueryClient();

  useEffect(() => {
    if (!enabled) {
      return;
    }

    let lastTouch = 0;
    const touch = () => {
      const now = Date.now();
      if (now - lastTouch < ACTIVITY_THROTTLE_MS) {
        return;
      }
      lastTouch = now;
      void authApi
        .activity()
        .then((status) =>
          queryClient.setQueryData<AuthStatus>(authKeys.status, (current) => {
            if (!current) {
              return status;
            }
            if (!status.unlocked) {
              return status;
            }
            if (!current.unlocked) {
              return current;
            }
            return {
              ...current,
              locked: status.locked,
              lockedUntil: status.lockedUntil,
              inactiveLockMinutes: status.inactiveLockMinutes,
            };
          }),
        )
        .catch(() => {
          // The status poll will detect an expired session and redirect.
        });
    };

    const events: Array<keyof WindowEventMap> = ["pointerdown", "keydown", "wheel"];
    for (const event of events) {
      window.addEventListener(event, touch, { passive: true });
    }

    return () => {
      for (const event of events) {
        window.removeEventListener(event, touch);
      }
    };
  }, [enabled, queryClient]);
}
