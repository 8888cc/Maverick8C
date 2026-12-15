// Miniquad injects these sections into its generated MainActivity.java.

//% IMPORTS
import maverick.saf.SafBridge;
//% END

//% MAIN_ACTIVITY_ON_CREATE
SafBridge.attach(this);
SafBridge.initializeNative();
//% END

//% MAIN_ACTIVITY_ON_ACTIVITY_RESULT
if (SafBridge.handleActivityResult(requestCode, resultCode, data)) {
    return;
}
//% END
