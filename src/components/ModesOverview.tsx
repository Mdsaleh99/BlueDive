import { Badge, Callout, Flex, Heading, RadioCards, Text } from "@radix-ui/themes";
import type { Mode } from "../lib/api";
import { MODES_IN_ORDER, MODE_PRESENTATION } from "../lib/modeNames";
import { ModeIcon } from "./ModeIcon";

interface ModesOverviewProps {
  /** The mode goals use right now. */
  selectedMode: Mode;
  /** False until the user has agreed to let BlueDive click and type. The acting modes stay off until then. */
  isActingAllowed: boolean;
  /** Set when the core refused a choice. */
  problem: string | null;
  onChoose: (mode: Mode) => void;
}

/**
 * The four ways BlueDive can work, as buttons. Choosing one here changes the Dock too, and the
 * other way round, because the core keeps the choice.
 */
export function ModesOverview({ selectedMode, isActingAllowed, problem, onChoose }: ModesOverviewProps) {
  return (
    <section aria-labelledby="modes-heading">
      <Heading id="modes-heading" size="3" mb="1">
        How BlueDive works
      </Heading>
      <Text as="p" size="2" color="gray" mb="2">
        Pick a mode. The Dock uses the same one.
      </Text>
      <RadioCards.Root
        value={selectedMode}
        onValueChange={(value) => onChoose(value as Mode)}
        columns={{ initial: "1", sm: "2" }}
        gap="2"
        aria-labelledby="modes-heading"
      >
        {MODES_IN_ORDER.map((mode) => {
          const { name, explanation, actsForReal } = MODE_PRESENTATION[mode];
          return (
            <RadioCards.Item key={mode} value={mode} disabled={actsForReal && !isActingAllowed}>
              <Flex direction="column" gap="2" width="100%">
                <Flex align="center" gap="2">
                  <ModeIcon mode={mode} size={18} />
                  <Text weight="bold" size="2">
                    {name}
                  </Text>
                </Flex>
                <Text size="1" color="gray">
                  {explanation}
                </Text>
                <Badge color={actsForReal ? "amber" : "green"} style={{ alignSelf: "flex-start" }}>
                  {actsForReal ? "Acts for real" : "Touches nothing"}
                </Badge>
              </Flex>
            </RadioCards.Item>
          );
        })}
      </RadioCards.Root>
      {problem !== null && (
        <Callout.Root color="red" role="alert" mt="2">
          <Callout.Text>{problem}</Callout.Text>
        </Callout.Root>
      )}
    </section>
  );
}
