import {
  DarkTheme,
  type LinkingOptions,
  NavigationContainer,
  createNavigationContainerRef,
  getStateFromPath as defaultStateFromPath,
} from "@react-navigation/native";
import { createNativeStackNavigator } from "@react-navigation/native-stack";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";

import { useDeps } from "../state/deps";
import { ApprovalDetailScreen, ApprovalsScreen } from "../screens/ApprovalsScreen";
import CoresScreen from "../screens/CoresScreen";
import DevicesScreen from "../screens/DevicesScreen";
import EditorScreen from "../screens/EditorScreen";
import HomeScreen from "../screens/HomeScreen";
import LoginScreen from "../screens/LoginScreen";
import ManagerScreen from "../screens/ManagerScreen";
import PairingScreen from "../screens/PairingScreen";
import ReviewScreen from "../screens/ReviewScreen";
import SettingsScreen from "../screens/SettingsScreen";
import { colors } from "../ui/theme";
import type { RootStackParamList } from "./types";

const Stack = createNativeStackNavigator<RootStackParamList>();

export const navigationRef = createNavigationContainerRef<RootStackParamList>();

export const linkingConfig = {
  screens: {
    Pairing: "pair",
    ApprovalDetail: "approval/:coreId/:approvalId",
  },
};

type LinkState = NonNullable<ReturnType<typeof defaultStateFromPath>>;

/**
 * Deep links (`orkestr://pair?offer=…`, `orkestr://approval/<core>/<id>`):
 * the linked screen opens on top of its normal parents (Cores, Overview),
 * so Back leads somewhere; signed out, the link opens sign-in first (a
 * pairing offer is resumed after sign-in, see LoginScreen).
 */
export function buildLinking(isAuthenticated: () => boolean): LinkingOptions<RootStackParamList> {
  return {
    prefixes: ["orkestr://"],
    config: linkingConfig,
    getStateFromPath: (path, options) => {
      const state = defaultStateFromPath(path, options) as LinkState | undefined;
      const leaf = state?.routes[state.routes.length - 1];
      if (!state || !leaf) return state;
      const params = (leaf.params ?? {}) as { offer?: unknown; coreId?: unknown };
      if (!isAuthenticated()) {
        const offer = leaf.name === "Pairing" && typeof params.offer === "string" ? params.offer : undefined;
        return { routes: [{ name: "Login", ...(offer ? { params: { offer } } : {}) }] } as LinkState;
      }
      if (leaf.name === "Pairing") return { index: 1, routes: [{ name: "Cores" }, leaf] } as LinkState;
      if (leaf.name === "ApprovalDetail" && typeof params.coreId === "string") {
        return { index: 2, routes: [{ name: "Cores" }, { name: "Home", params: { coreId: params.coreId } }, leaf] } as LinkState;
      }
      return state;
    },
  };
}

const theme = {
  ...DarkTheme,
  colors: { ...DarkTheme.colors, background: colors.bg, card: colors.surface, text: colors.text, border: colors.border, primary: colors.accent },
};

export function RootNavigator({ initial, onReady }: { initial: keyof RootStackParamList; onReady?: () => void }) {
  const { t } = useTranslation();
  const { core } = useDeps();
  const linking = useMemo(() => buildLinking(() => core.session?.authenticated === true), [core]);
  return (
    <NavigationContainer ref={navigationRef} linking={linking} theme={theme} onReady={onReady}>
      <Stack.Navigator
        initialRouteName={initial}
        screenOptions={{ headerStyle: { backgroundColor: colors.surface }, headerTintColor: colors.text, contentStyle: { backgroundColor: colors.bg } }}
      >
        <Stack.Screen name="Login" component={LoginScreen} options={{ headerShown: false }} />
        <Stack.Screen name="Cores" component={CoresScreen} options={{ title: t("nav.cores") }} />
        <Stack.Screen name="Pairing" component={PairingScreen} options={{ title: t("nav.pairing") }} />
        <Stack.Screen name="Home" component={HomeScreen} options={{ title: t("nav.home") }} />
        <Stack.Screen name="Approvals" component={ApprovalsScreen} options={{ title: t("nav.approvals") }} />
        <Stack.Screen name="ApprovalDetail" component={ApprovalDetailScreen} options={{ title: t("nav.approvalDetail") }} />
        <Stack.Screen name="Manager" component={ManagerScreen} options={{ title: t("nav.manager") }} />
        <Stack.Screen name="Review" component={ReviewScreen} options={{ title: t("nav.review") }} />
        <Stack.Screen name="Editor" component={EditorScreen} options={{ title: t("nav.editor") }} />
        <Stack.Screen name="Devices" component={DevicesScreen} options={{ title: t("nav.devices") }} />
        <Stack.Screen name="Settings" component={SettingsScreen} options={{ title: t("nav.settings") }} />
      </Stack.Navigator>
    </NavigationContainer>
  );
}
