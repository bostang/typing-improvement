//! Built-in English word list for offline drills, roughly ordered from most to least
//! common, with extra coverage for rarer letters (j, k, q, v, x, z) so every key can
//! be drilled with real words.

use std::sync::OnceLock;

const COMMON: &str = "
the be to of and a in that have it for not on with he as you do at this but his by
from they we say her she or an will my one all would there their what so up out if
about who get which go me when make can like time no just him know take people into
year your good some could them see other than then now look only come its over think
also back after use two how our work first well way even new want because any these
give day most us is was are been has had were said did made find long down very much
before must through where should more great little world still own same tell call try
place again ask feel point hand high keep last never start might next show life few
house while help home small turn here why let both city large often under name every
play live move week story mind state need few become leave put mean public read since
group thing problem fact head yet lot today early really kind change open water hard
money family book idea young end best seem near light learn word along watch power
sure body face force member answer able real reason class focus plan already happen
order build stay fall line test less cause free walk grow offer remember love begin
area area human lead without stand once job between child music money future decide
quick quite question quality quiet quote require square equal unique technique quiz
quarter queen quest equip acquire liquid request conquer frequent sequence quantity
quickly quietly earthquake squeeze quit queue equation qualify inquire antique
size zero zone amazing organize realize recognize prize lazy crazy freeze puzzle dozen
breeze magazine horizon citizen analyze zoom zebra blaze dazzle buzz fuzzy jazz maze
gaze cozy frozen hazard wizard zigzag seize zeal zest emphasize summarize apologize
next example explain box six fix mix tax text extra expect experience exercise exact
express complex index relax exist exit oxygen flexible anxiety luxury maximum taxi
expert explore extend excellent excuse exchange excite expand expense export approximate
just job join journey judge jump joy major object project subject enjoy adjust injury
june july jacket juice jungle jewel joke jolly juggle majority objective reject justice
know keep kind key kid kitchen knee knife knock look make take think work book walk
talk thank back black check quick speak break market keyboard skill skin sky ask desk
risk task milk park dark rock lake bike cake week weekend kingdom kindness knowledge
very have give live love move over even never every voice value visit view vote save
leave brave above avoid level seven travel vivid victory village valley vacation
village evening heavy wave drive solve active native effective positive creative
with was what when why who how window wonder world write word work water wait wall
warm wish wise wild wide winter answer between follow window swim sweet switch twelve
you your year yes yet young yellow yesterday any many very yoga yard yield youth style
system type rhythm mystery symbol typical physical gym cycle crystal analysis everyday
be but by been before both bring brother bright brain break bridge build busy buy
better about table able possible number member remember rubber bubble lobby hobby
people put place point part paper party past pay peace perfect person phone picture
piece plant play please pocket power practice prepare present pretty private produce
happy apple upper support suppose opposite approach shopping simple sample example
can come call car care carry case catch center certain chance change chair choose
clean clear climb close cloud coach coffee cold color common company complete control
did do does done door down draw dream dress drink drop during dance danger deep
different difficult dinner direct discover distance doctor double doubt driver duty
far fast father fear feel field fight figure fill final fine finish fire fish fit
floor flower fly follow food foot forest forget form forward friend front fruit full
game garden gather gentle get gift girl glad glass goal gold grace grand grass green
ground guess guide habit half hall happy hard hate health hear heart heat hello hill
history hold hope horse hospital hot hotel hour huge hundred hungry hurry
ice image imagine important improve include increase inside instead interest island
lamp land language large late laugh law layer learn least left lesson letter library
lift light limit list listen little local long lose loud low lucky lunch
machine main manage map mark match matter maybe meal measure meet memory message metal
middle minute mirror miss modern moment month moon morning mother mountain mouth
music narrow nation nature near neck need neighbor nervous net night noise normal north
note nothing notice novel now nurse ocean offer office often oil old open orange
outside own page pain paint pair pale parent patient pattern pause pencil perhaps
pick pilot pink plain planet plate pool poor popular pour prefer press price prince
print promise proud provide pull pure purpose push rain raise range rapid rare rate
reach ready record red relax remain repeat reply report rest result return rich ride
right ring rise river road role roll roof room root rope rose rough round route row
rule run rush safe salt sand scene school science score sea search season seat second
secret seed sell send sense serious serve settle shadow shape share sharp sheep shelf
shine ship shirt shoe shoot shop short shoulder shout side sign silent silver simple
sing single sister sit skill sleep slow smart smile smooth snow soft soil soldier son
song soon sound soup south space speed spend spirit sport spring stage star step stick
stone stop storm straight strange street strong student study success sudden sugar
summer sun supper surface surprise table tail talent teach team tear tell term thank
theory thick thin thought thread throw ticket tiny tired title together tomorrow tone
tool tooth top touch tour toward town track trade train travel tree trip trouble truck
true trust truth turn uncle under understand until upon useful usual
village visit voice wake warm wash waste wear weather weight welcome west wheel whole
wife win wind wing winner wire wise woman wood wool worry write wrong
attention balance beauty belief calm career celebrate challenge character choice
clarity comfort commit community confidence connect courage curious daily decision
discipline effort energy focus freedom gratitude growth honest humble identity insight
journey kindness patience peace practice progress purpose reflect resilience respect
routine silence simple steady strength wisdom courage gentle mindful moment notice
consistent deliberate habit improve mastery momentum persist priority schedule
";

const CONTRACTIONS: &[&str] = &[
    "don't",
    "it's",
    "i'm",
    "you're",
    "we're",
    "they're",
    "can't",
    "won't",
    "isn't",
    "that's",
    "there's",
    "let's",
    "i've",
    "you've",
    "what's",
    "doesn't",
    "didn't",
    "wasn't",
    "aren't",
    "couldn't",
    "shouldn't",
    "wouldn't",
    "here's",
    "she's",
    "he's",
];

/// The word list with duplicates removed, most common first.
pub fn list() -> &'static [&'static str] {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut seen = std::collections::BTreeSet::new();
        COMMON
            .split_whitespace()
            .filter(|w| seen.insert(*w))
            .collect()
    })
}

pub fn contractions() -> &'static [&'static str] {
    CONTRACTIONS
}

/// The most frequent `n` words, for warm-up drills.
pub fn top(n: usize) -> &'static [&'static str] {
    let l = list();
    &l[..n.min(l.len())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_is_clean_and_covers_every_letter() {
        let l = list();
        assert!(l.len() > 900, "only {} words", l.len());
        for w in l {
            assert!(w.chars().all(|c| c.is_ascii_lowercase()), "bad word {w:?}");
        }
        for c in 'a'..='z' {
            let n = l.iter().filter(|w| w.contains(c)).count();
            assert!(n >= 12, "letter {c} only appears in {n} words");
        }
    }
}
