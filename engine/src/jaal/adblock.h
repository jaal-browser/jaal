#ifndef JAAL_ADBLOCK_H_
#define JAAL_ADBLOCK_H_

class Profile;

namespace jaal {

// Loads the built-in uBlock Origin into `profile` when its switch is on.
// Chrome calls it through g_jaal_add_component_extensions while the profile's
// extension system starts; adblock_set calls it when the switch turns on.
void AddBundledExtension(Profile* profile);

}  // namespace jaal

#endif  // JAAL_ADBLOCK_H_
