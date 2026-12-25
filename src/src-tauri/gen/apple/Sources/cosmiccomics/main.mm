#include "bindings/bindings.h"
#import <Foundation/Foundation.h>

int main(int argc, char * argv[]) {
	// Written in Swift, which this file cannot name.
	[NSClassFromString(@"CosmicWidgetBridge") performSelector:NSSelectorFromString(@"start")];
	ffi::start_app();
	return 0;
}
