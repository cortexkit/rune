#!/bin/sh
# The pill changes cells twice while the segments and labels keep their positions in LTR and RTL.
exec scripts/motion-audit/gate segmented-hug -- -p rune-kit-core --lib hug_indicator_motion_gate
