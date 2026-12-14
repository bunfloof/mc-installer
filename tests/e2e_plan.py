# reads the plan the panel put in an install script, shared by the e2e tests

import base64
import gzip
import json


def plan_of(script):
    start = script.index("<<'MCI_PLAN_END'\n") + len("<<'MCI_PLAN_END'\n")
    packed = base64.b64decode(script[start : script.index("\nMCI_PLAN_END", start)])
    if packed[:2] == b"\x1f\x8b":
        packed = gzip.decompress(packed)
    return json.loads(packed)
