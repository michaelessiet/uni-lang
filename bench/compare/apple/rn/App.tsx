// The benchmark's list in React Native: a header and a FlatList of 10,000 rows (rendered in
// windows as it scrolls), each a bold "Row N" over a gray "Item number N of 10000", 52 points
// tall. Copied over the App.tsx of a fresh `npx @react-native-community/cli init ListRN`.
//
// After the first render is committed, the next animation frame logs FIRST_FRAME (as the web
// apps do with requestAnimationFrame); patch_ios.py makes the iOS app write that line to
// standard output, where `xcrun simctl launch --console-pty` shows it.
import React, {useEffect} from 'react';
import {FlatList, StatusBar, StyleSheet, Text, View} from 'react-native';
import {SafeAreaProvider, SafeAreaView} from 'react-native-safe-area-context';

const COUNT = 10000;
const ROW = 52;
const DATA = Array.from({length: COUNT}, (_, i) => i);

function Row({i}: {i: number}) {
  return (
    <View style={styles.row}>
      <Text style={styles.title}>{`Row ${i}`}</Text>
      <Text style={styles.sub}>{`Item number ${i} of ${COUNT}`}</Text>
    </View>
  );
}

export default function App() {
  useEffect(() => {
    requestAnimationFrame(() => console.log('FIRST_FRAME'));
  }, []);
  return (
    <SafeAreaProvider>
      <SafeAreaView style={styles.screen} edges={['top']}>
        <StatusBar barStyle="dark-content" />
        <View style={styles.header}>
          <Text style={styles.headerText}>10,000 rows</Text>
        </View>
        <FlatList
          data={DATA}
          keyExtractor={i => String(i)}
          renderItem={({item}) => <Row i={item} />}
          getItemLayout={(_, index) => ({length: ROW, offset: ROW * index, index})}
        />
      </SafeAreaView>
    </SafeAreaProvider>
  );
}

const styles = StyleSheet.create({
  screen: {flex: 1, backgroundColor: '#fff'},
  header: {
    height: 44,
    justifyContent: 'center',
    paddingHorizontal: 16,
    backgroundColor: '#eee',
    borderBottomWidth: StyleSheet.hairlineWidth,
    borderBottomColor: '#ccc',
  },
  headerText: {fontSize: 16, fontWeight: 'bold', color: '#000'},
  row: {
    height: ROW,
    justifyContent: 'center',
    paddingHorizontal: 16,
    borderBottomWidth: StyleSheet.hairlineWidth,
    borderBottomColor: '#ddd',
  },
  title: {fontSize: 15, fontWeight: 'bold', color: '#000'},
  sub: {fontSize: 13, color: '#777'},
});
