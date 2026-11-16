import { isNative, nativeWallet } from './mobile.mjs';
let scanning = false;
export async function scanQR(purpose) {
  if (!isNative) {
    throw new Error('Use the Cairn phone app to scan with your camera.');
  }
  if (scanning) {
    throw new Error('A QR scan is already open.');
  }
  scanning = true;
  try {
    const result = await nativeWallet.scanQR({
      purpose: purpose === 'pairing' ? 'pairing' : 'address',
    });
    if (result?.cancelled || !result?.ScanResult) {
      return null;
    }
    if (
      result.format !== 0 ||
      typeof result.ScanResult !== 'string' ||
      result.ScanResult.length > 1024
    ) {
      throw new Error('Invalid QR data.');
    }
    return result.ScanResult;
  } catch (error) {
    if (/cancel/i.test(error.message || '')) {
      return null;
    }
    if (/permission|denied/i.test(error.message || '')) {
      throw new Error(
        'Camera access was denied. You can still enter the address or pairing code manually.',
      );
    }
    throw new Error('Could not read this QR code. Try again or enter the details manually.');
  } finally {
    scanning = false;
  }
}
