loc_20052,0x8,0 ; first JNZ also carries ZF to the shared block
loc_20059,0,0x8 ; shared JZ consumes the incoming ZF
loc_200A2,0x38,0 ; JNE carries ZF/SF/OF from CMP to the shared JLE
loc_200AA,0,0x38 ; shared JLE consumes the incoming flags
loc_20230,0,0x20 ; JO consumes incoming overflow
loc_20240,0,0x20 ; JNO consumes incoming overflow
loc_20320,0x3f,0x1 ; ADC consumes carry and materializes result flags
loc_20340,0x8,0 ; BSF materializes ZF
loc_20360,0x3f,0 ; SCASD materializes comparison flags
loc_20370,0x3f,0 ; SCASD materializes comparison flags
