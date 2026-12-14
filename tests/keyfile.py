# the cf api key lives OUTSIDE the project folder on purpose so nothing published/zipped/uploaded from here can ever carry it. put yours in ~/.config/mc-installers/curseforge_key (one line, only readable by you) or point MCI_CURSEFORGE_KEY_FILE at another file. no test prints it

import os
from pathlib import Path

KEY_FILE = Path(os.environ.get("MCI_CURSEFORGE_KEY_FILE") or Path.home() / ".config" / "mc-installers" / "curseforge_key")
