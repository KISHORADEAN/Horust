package dev.mihondesktop.fixture;
import eu.kanade.tachiyomi.source.online.HttpSource;
import eu.kanade.tachiyomi.source.model.*;
import java.util.*;
import rx.Observable;
public class Demo extends HttpSource {
 public String getName(){ return "Uji Desktop"; }
 public String getLang(){ return "id"; }
 public String getBaseUrl(){ return "http://127.0.0.1:14601"; }
 public boolean getSupportsLatest(){ return false; }
 public Observable<MangasPage> fetchPopularManga(int page){
  SManga m = SManga.Companion.create(); m.setUrl("/uji"); m.setTitle("Lintasan APK"); m.setAuthor("Uji");
  return Observable.just(new MangasPage(Collections.singletonList(m),false));
 }
 public Observable<MangasPage> fetchSearchManga(int page, String q, FilterList filters){ return fetchPopularManga(page); }
 public Observable<SManga> fetchMangaDetails(SManga m){return Observable.just(m);}
 public Observable<List<SChapter>> fetchChapterList(SManga m){
  SChapter c = SChapter.Companion.create(); c.setName("Bab 1"); c.setUrl("/bab-1");
  return Observable.just(Collections.singletonList(c));
 }
 public Observable<List<Page>> fetchPageList(SChapter c){
  List<Page> ps=new ArrayList<>();
  for(int i=0;i<3;i++) ps.add(new Page(i,"",getBaseUrl()+"/"+i+".png",null));
  return Observable.just(ps);
 }
}
