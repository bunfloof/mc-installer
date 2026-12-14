import { faCubes, faCubesStacked, faPlug, faPuzzlePiece } from '@fortawesome/free-solid-svg-icons';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { useEffect, useMemo } from 'react';
import { Extension, type ExtensionContext } from 'shared';
import Sidebar from '@/elements/navigation/Sidebar.tsx';
import { useServerStore } from '@/stores/server.ts';
import InstallWatcher from './components/InstallWatcher.tsx';
import SettingsPage from './pages/admin/SettingsPage.tsx';
import ModpacksPage from './pages/modpacks/ModpacksPage.tsx';
import ModsPage from './pages/mods/ModsPage.tsx';
import PluginsPage from './pages/plugins/PluginsPage.tsx';
import VersionsPage from './pages/versions/VersionsPage.tsx';
import './app.css';

let chosenEggs: string[] = []; // eggs an admin picked for the pages, empty = every server that starts java

const JAVA = /(?:^|[\s;&|(`"'/])java(?:\s|$)/; // same "starts java" check the backend uses

function HideOnOtherServers() { // hides our menu entries on non-mc servers. the panel builds the menu before the server loads so a route filter can't do it, the pages also say so if someone types the url
  const egg = useServerStore((state) => state.server?.egg);
  const startup = useServerStore((state) => state.server?.startup);

  const shown = useMemo(() => {
    if (!egg) return true;
    if (chosenEggs.length > 0) return chosenEggs.includes(egg.uuid);
    if (typeof startup !== 'string' || startup === '') return true;

    return (
      JAVA.test(startup) ||
      Object.values(egg.startupCommands ?? {}).some((command) => typeof command === 'string' && JAVA.test(command))
    );
  }, [egg, startup]);

  useEffect(() => {
    if (shown) return;
    return Sidebar.Link.addRenderInterceptor((element, props) =>
      typeof props.to === 'string' && /^\/server\/[^/]+\/(versions|modpacks|mods|plugins)$/.test(props.to) ? <></> : element,
    );
  }, [shown]);

  return null;
}

class MinecraftInstallerExtension extends Extension {
  public cardConfigurationPage: React.FC | null = SettingsPage;
  public cardIcon = (<FontAwesomeIcon icon={faCubes} />);

  public initialize(ctx: ExtensionContext): void {
    const versions = this.getIndexVariable<boolean>('versions') !== false; // backend puts these in the page: whether an admin switched the pages on
    const modpacks = this.getIndexVariable<boolean>('modpacks') !== false;
    const mods = this.getIndexVariable<boolean>('mods') !== false;
    const plugins = this.getIndexVariable<boolean>('plugins') !== false;
    const eggs = this.getIndexVariable<unknown>('eggs');
    chosenEggs = Array.isArray(eggs) ? eggs.filter((egg): egg is string => typeof egg === 'string') : [];

    ctx.extensionRegistry.enterRoutes((routes) =>
      routes.addServerRoute({
        name: 'Versions',
        icon: faCubes,
        path: '/versions/*',
        element: VersionsPage,
        permission: 'minecraft.read',
        filter: () => versions,
      }),
    );
    ctx.extensionRegistry.enterRoutes((routes) =>
      routes.addServerRoute({
        name: 'Modpacks',
        icon: faCubesStacked,
        path: '/modpacks/*',
        element: ModpacksPage,
        permission: 'minecraft.read',
        filter: () => modpacks,
      }),
    );
    ctx.extensionRegistry.enterRoutes((routes) => // both entries stay on every mc server so someone looking for plugins on a forge server finds the page and it tells them why there are none
      routes.addServerRoute({
        name: 'Mods',
        icon: faPuzzlePiece,
        path: '/mods/*',
        element: ModsPage,
        permission: 'minecraft.read',
        filter: () => mods,
      }),
    );
    ctx.extensionRegistry.enterRoutes((routes) =>
      routes.addServerRoute({
        name: 'Plugins',
        icon: faPlug,
        path: '/plugins/*',
        element: PluginsPage,
        permission: 'minecraft.read',
        filter: () => plugins,
      }),
    );
    ctx.extensionRegistry.enterPages((pages) => pages.server.prependedComponents.push(HideOnOtherServers, InstallWatcher));

    ctx.extensionRegistry.enterPermissionIcons((icons) =>
      icons
        .addServerPermissionIcon('minecraft', <FontAwesomeIcon icon={faCubes} />)
        .addAdminPermissionIcon('minecraft', <FontAwesomeIcon icon={faCubes} />),
    );
  }
}

export default new MinecraftInstallerExtension();
